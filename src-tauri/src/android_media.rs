//! Android media session (T4.4–T4.6): mirrors the player into the Kotlin
//! `PlaybackService` (foreground service, media notification, lock screen
//! and home-screen widgets) and receives its buttons back. The Rust player
//! stays the source of truth.

// JNI needs raw pointers from the Android runtime and an exported symbol.
#![allow(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use jni::JNIEnv;
use jni::objects::{JClass, JObject, JValue};
use jni::sys::{jint, jlong};
use sonora_audio::PlaybackState;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::player::{Player, PlayerStateView};
use crate::state::AppState;

static APP: OnceLock<AppHandle> = OnceLock::new();

const PLAY: jint = 1;
const PAUSE: jint = 2;
const TOGGLE: jint = 3;
const NEXT: jint = 4;
const PREVIOUS: jint = 5;
const SEEK: jint = 6;
const LIKE: jint = 7;
/// The audio route changed (Bluetooth or wired headphones came or went).
const ROUTE_CHANGED: jint = 8;
/// Cover size for the notification, lock screen and widgets.
const COVER_PX: u32 = 512;

/// The other device whose playback the notification and the widgets show
/// while the phone itself is idle (Connect): their buttons control it.
static REMOTE: Mutex<Option<String>> = Mutex::new(None);

fn remote_id() -> Option<String> {
    REMOTE.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

fn set_remote(id: Option<String>) {
    *REMOTE.lock().unwrap_or_else(|p| p.into_inner()) = id;
}

struct Shown {
    title: String,
    artist: String,
    album: String,
    duration_ms: i64,
    position_ms: i64,
    playing: bool,
    /// Loading or buffering: the notification says so.
    loading: bool,
    liked: bool,
    art: Option<String>,
}

/// `ndk-context` holds the JavaVM and the app context (neither tao nor wry
/// set it up; `cpal` needs it too). Nothing touches it before this is true:
/// `ndk_context::android_context()` panics while uninitialized.
static CONTEXT_READY: AtomicBool = AtomicBool::new(false);

/// Initializes `ndk-context` from the activity, on its own thread. Called
/// once the UI is up (`app_ready`), when the activity surely exists.
pub fn init_context(window: &tauri::WebviewWindow) {
    if CONTEXT_READY.load(Ordering::Acquire) {
        return;
    }
    let result = window.with_webview(|webview| {
        webview.jni_handle().exec(|env, activity, _webview| {
            if CONTEXT_READY.load(Ordering::Acquire) {
                return;
            }
            let Ok(vm) = env.get_java_vm() else {
                tracing::error!("no JavaVM for ndk-context");
                return;
            };
            // The application context outlives any activity (rotations, the service).
            let app_ctx = env
                .call_method(
                    activity,
                    "getApplicationContext",
                    "()Landroid/content/Context;",
                    &[],
                )
                .and_then(|v| v.l());
            let Ok(app_ctx) = app_ctx else {
                tracing::error!("no application context for ndk-context");
                return;
            };
            let Ok(global) = env.new_global_ref(app_ctx) else {
                return;
            };
            // SAFETY: the VM pointer is valid for the whole process, and the
            // global reference is leaked on purpose so it never goes away.
            unsafe {
                ndk_context::initialize_android_context(
                    vm.get_java_vm_pointer().cast(),
                    global.as_obj().as_raw().cast(),
                );
            }
            std::mem::forget(global);
            CONTEXT_READY.store(true, Ordering::Release);
            tracing::info!("android context ready");
            // Show what is already playing (e.g. restored) now that we can.
            if let Some(app) = APP.get()
                && let Some(p) = app.try_state::<Arc<Player>>()
            {
                tauri::async_runtime::spawn(refresh(app.clone(), p.state()));
            }
        });
    });
    if let Err(e) = result {
        tracing::error!("cannot reach the Android activity: {e}");
    }
}

/// Calls `PlaybackService.update(...)` on the Java side.
fn push(s: &Shown) -> jni::errors::Result<()> {
    if !CONTEXT_READY.load(Ordering::Acquire) {
        return Ok(());
    }
    let ctx = ndk_context::android_context();
    // SAFETY: ndk-context holds the process-wide JavaVM and a global
    // reference to the Android context for the app's whole lifetime.
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast())? };
    let mut env = vm.attach_current_thread()?;
    // SAFETY: see above; the reference is global and never deleted here.
    let context = unsafe { JObject::from_raw(ctx.context().cast()) };
    // This thread is not a Java thread: app classes come from the app's loader.
    let loader = env
        .call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    let name = env.new_string("app.sonora.player.PlaybackService")?;
    let class = env
        .call_method(
            &loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )?
        .l()?;
    let class = JClass::from(class);
    let title = env.new_string(&s.title)?;
    let artist = env.new_string(&s.artist)?;
    let album = env.new_string(&s.album)?;
    let art: JObject = match &s.art {
        Some(p) => env.new_string(p)?.into(),
        None => JObject::null(),
    };
    env.call_static_method(
        class,
        "update",
        "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;JJZZZLjava/lang/String;)V",
        &[
            JValue::Object(&context),
            JValue::Object(&title),
            JValue::Object(&artist),
            JValue::Object(&album),
            JValue::Long(s.duration_ms),
            JValue::Long(s.position_ms),
            JValue::Bool(u8::from(s.playing)),
            JValue::Bool(u8::from(s.loading)),
            JValue::Bool(u8::from(s.liked)),
            JValue::Object(&art),
        ],
    )?;
    Ok(())
}

async fn liked(app: &AppHandle, id: &str) -> bool {
    let Ok(db) = app.state::<AppState>().db().await else {
        return false;
    };
    db.read(sonora_library::likes::liked_ids)
        .map(|ids| ids.iter().any(|i| i == id))
        .unwrap_or(false)
}

async fn refresh(app: AppHandle, view: PlayerStateView) {
    let Some(entry) = view.current.clone() else {
        let empty = Shown {
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            duration_ms: 0,
            position_ms: 0,
            playing: false,
            loading: false,
            liked: false,
            art: None,
        };
        let _ = tauri::async_runtime::spawn_blocking(move || push(&empty)).await;
        return;
    };
    let t = entry.track;
    let images = app.state::<AppState>().images.clone();
    let art = match (images, t.thumbnail.as_ref()) {
        (Some(images), Some(th)) if !th.url.starts_with("sonora-cover:") => images
            .file(&th.url, COVER_PX)
            .await
            .ok()
            .map(|p| p.to_string_lossy().into_owned()),
        _ => None,
    };
    let shown = Shown {
        liked: liked(&app, &t.video_id).await,
        title: t.title.clone(),
        artist: t.artist_names(),
        album: t
            .album
            .as_ref()
            .map(|a| a.title.clone())
            .unwrap_or_default(),
        duration_ms: t.duration_ms.unwrap_or(view.duration_ms) as i64,
        position_ms: view.position_ms as i64,
        playing: playing(view.status),
        loading: loading(view.status),
        art,
    };
    let done = tauri::async_runtime::spawn_blocking(move || push(&shown)).await;
    if let Ok(Err(e)) = done {
        tracing::warn!("media notification not updated: {e}");
    }
}

/// What the notification shows: this phone's player while it plays; else
/// what plays on another device of the account (in real time, with its
/// buttons sent there); else this phone's last song, paused.
async fn refresh_any(app: AppHandle) {
    let Some(player) = app.try_state::<Arc<Player>>().map(|p| p.inner().clone()) else {
        return;
    };
    let view = player.state();
    if !playing(view.status) {
        let devices = crate::connect::devices(&app);
        if let Some(d) = crate::connect::playing_elsewhere(&devices).cloned()
            && let Some(t) = d.track.clone()
        {
            set_remote(Some(d.id.clone()));
            let english = app
                .state::<AppState>()
                .settings
                .lock()
                .map(|s| matches!(s.appearance.language, sonora_common::settings::Language::En))
                .unwrap_or(false);
            let images = app.state::<AppState>().images.clone();
            let art = match (images, t.thumbnail.as_ref()) {
                (Some(images), Some(th)) if !th.url.starts_with("sonora-cover:") => images
                    .file(&th.url, COVER_PX)
                    .await
                    .ok()
                    .map(|p| p.to_string_lossy().into_owned()),
                _ => None,
            };
            let shown = Shown {
                liked: liked(&app, &t.video_id).await,
                title: t.title.clone(),
                artist: t.artist_names(),
                album: if english {
                    format!("Playing on {}", d.name)
                } else {
                    format!("Sonando en {}", d.name)
                },
                duration_ms: d.duration_ms.max(t.duration_ms.unwrap_or(0)) as i64,
                position_ms: d.position_ms as i64,
                playing: true,
                loading: false,
                art,
            };
            let done = tauri::async_runtime::spawn_blocking(move || push(&shown)).await;
            if let Ok(Err(e)) = done {
                tracing::warn!("media notification not updated: {e}");
            }
            return;
        }
    }
    set_remote(None);
    refresh(app, view).await;
}

/// Playing, or about to (the notification shows pause and stays).
fn playing(status: PlaybackState) -> bool {
    matches!(
        status,
        PlaybackState::Playing | PlaybackState::Buffering | PlaybackState::Loading
    )
}

fn loading(status: PlaybackState) -> bool {
    matches!(status, PlaybackState::Buffering | PlaybackState::Loading)
}

/// Follows the player (track, play/pause, like) into the media session.
pub fn start(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let Some(player) = app.try_state::<Arc<Player>>() else {
        return;
    };
    let last: Arc<Mutex<Option<(String, bool, bool)>>> = Arc::default();
    let handle = app.clone();
    player.observe(move |view| {
        let key = view.current.as_ref().map(|e| {
            (
                e.track.video_id.clone(),
                playing(view.status),
                loading(view.status),
            )
        });
        {
            let mut l = last.lock().unwrap_or_else(|p| p.into_inner());
            if *l == key {
                return;
            }
            l.clone_from(&key);
        }
        tauri::async_runtime::spawn(refresh_any(handle.clone()));
    });
    // Another device started, changed song or stopped: the notification and
    // the widgets follow it in real time while the phone is idle.
    let seen: Arc<Mutex<Option<(String, String, bool)>>> = Arc::default();
    let handle = app.clone();
    crate::connect::ConnectDevicesChanged::listen(app, move |e| {
        let key = crate::connect::playing_elsewhere(&e.payload.0).map(|d| {
            (
                d.id.clone(),
                d.track
                    .as_ref()
                    .map(|t| t.video_id.clone())
                    .unwrap_or_default(),
                d.playing,
            )
        });
        {
            let mut l = seen.lock().unwrap_or_else(|p| p.into_inner());
            if *l == key {
                return;
            }
            l.clone_from(&key);
        }
        tauri::async_runtime::spawn(refresh_any(handle.clone()));
    });
    // Likes change the star in the notification and the widget.
    let handle = app.clone();
    crate::events::LibraryChanged::listen(app, move |e| {
        if e.payload.scope == crate::events::LibraryScope::Likes {
            tauri::async_runtime::spawn(refresh_any(handle.clone()));
        }
    });
}

async fn toggle_like(app: AppHandle, player: Arc<Player>) {
    let Some(track) = player.state().current.map(|e| e.track) else {
        return;
    };
    let now = !liked(&app, &track.video_id).await;
    let state = app.state::<AppState>();
    if let Err(e) = crate::commands::library::lib_set_liked(app.clone(), state, track, now).await {
        tracing::warn!("like from the notification failed: {}", e.message);
    }
}

/// The DJ's voice on the phone (Android's text to speech).
pub fn speak(text: &str, spanish: bool) -> jni::errors::Result<()> {
    if !CONTEXT_READY.load(Ordering::Acquire) {
        return Ok(());
    }
    let ctx = ndk_context::android_context();
    // SAFETY: as in `push`: process-wide JavaVM and a global context reference.
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast())? };
    let mut env = vm.attach_current_thread()?;
    // SAFETY: see above.
    let context = unsafe { JObject::from_raw(ctx.context().cast()) };
    let loader = env
        .call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    let name = env.new_string("app.sonora.player.PlaybackService")?;
    let class = env
        .call_method(
            &loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )?
        .l()?;
    let class = JClass::from(class);
    let text = env.new_string(text)?;
    env.call_static_method(
        class,
        "speak",
        "(Landroid/content/Context;Ljava/lang/String;Z)V",
        &[
            JValue::Object(&context),
            JValue::Object(&text),
            JValue::Bool(u8::from(spanish)),
        ],
    )?;
    Ok(())
}

/// Opens Android's installer for a downloaded update. False when Android
/// first needs the listener to allow installing apps from Sonora (its
/// settings page opens; the update is tried again after).
pub fn install_apk(path: &str) -> jni::errors::Result<bool> {
    if !CONTEXT_READY.load(Ordering::Acquire) {
        return Ok(false);
    }
    let ctx = ndk_context::android_context();
    // SAFETY: as in `push`: process-wide JavaVM and a global context reference.
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast())? };
    let mut env = vm.attach_current_thread()?;
    // SAFETY: see above.
    let context = unsafe { JObject::from_raw(ctx.context().cast()) };
    let loader = env
        .call_method(&context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    let name = env.new_string("app.sonora.player.PlaybackService")?;
    let class = env
        .call_method(
            &loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&name)],
        )?
        .l()?;
    let class = JClass::from(class);
    let path = env.new_string(path)?;
    env.call_static_method(
        class,
        "installApk",
        "(Landroid/content/Context;Ljava/lang/String;)Z",
        &[JValue::Object(&context), JValue::Object(&path)],
    )?
    .z()
}

/// The heart on the notification while it shows another device's song.
async fn toggle_remote_like(app: AppHandle, device: &str) {
    let devices = crate::connect::devices(&app);
    let Some(track) = devices
        .iter()
        .find(|d| d.id == device)
        .and_then(|d| d.track.clone())
    else {
        return;
    };
    let now = !liked(&app, &track.video_id).await;
    let state = app.state::<AppState>();
    if let Err(e) = crate::commands::library::lib_set_liked(app.clone(), state, track, now).await {
        tracing::warn!("like from the notification failed: {}", e.message);
    }
}

/// Buttons of the notification, lock screen, headphones and widgets.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_sonora_player_SonoraNative_command(
    _env: JNIEnv,
    _class: JClass,
    code: jint,
    arg: jlong,
) -> jni::sys::jboolean {
    // Whether the player got it: if not, the service offers to open the app.
    let Some(app) = APP.get() else {
        return jni::sys::JNI_FALSE;
    };
    let Some(player) = app.try_state::<Arc<Player>>().map(|p| p.inner().clone()) else {
        return jni::sys::JNI_FALSE;
    };
    // Showing another device's playback: its buttons go there.
    if code != ROUTE_CHANGED
        && let Some(device) = remote_id()
    {
        let cmd = match code {
            PLAY => Some(crate::connect::ConnectCommand::Play),
            PAUSE => Some(crate::connect::ConnectCommand::Pause),
            TOGGLE => Some(crate::connect::ConnectCommand::Toggle),
            NEXT => Some(crate::connect::ConnectCommand::Next),
            PREVIOUS => Some(crate::connect::ConnectCommand::Previous),
            SEEK => Some(crate::connect::ConnectCommand::Seek {
                position_ms: arg.max(0) as u64,
            }),
            _ => None,
        };
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            match cmd {
                Some(cmd) => {
                    if let Err(e) = crate::connect::command(&app, &device, cmd).await {
                        tracing::warn!(
                            "remote control from the notification failed: {}",
                            e.message
                        );
                    }
                }
                None if code == LIKE => toggle_remote_like(app, &device).await,
                None => {}
            }
        });
        return jni::sys::JNI_TRUE;
    }
    match code {
        PLAY => player.resume(),
        PAUSE => player.pause(),
        TOGGLE => player.toggle(),
        NEXT => player.next(),
        PREVIOUS => player.previous(),
        SEEK => player.seek(arg.max(0) as u64),
        LIKE => {
            tauri::async_runtime::spawn(toggle_like(app.clone(), player));
        }
        ROUTE_CHANGED => player.reopen_output(),
        _ => {}
    }
    jni::sys::JNI_TRUE
}
