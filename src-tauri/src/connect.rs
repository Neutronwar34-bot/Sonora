//! Connect (docs/specs/cloud.md, T5.0): see and control what plays on the
//! other devices of the same Sonora account, and hand playback over between
//! them. One `connect_sync` RPC per cycle publishes this device's state,
//! collects the commands sent to it and lists the other devices online.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sonora_audio::PlaybackState;
use sonora_common::Track;
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio::sync::Notify;

use crate::cloud_account::{cloud, cloud_err};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::player::queue::PlayContext;
use crate::player::{Player, PlayerStateView};
use crate::state::AppState;

const DEVICE_ID_KEY: &str = "connect.device_id";
const DEVICE_NAME_KEY: &str = "connect.device_name";
/// Poll pace: someone is controlling (a command in the last 2 min).
const FAST: Duration = Duration::from_millis(1500);
/// Another device is online.
const ONLINE: Duration = Duration::from_secs(3);
/// Alone.
const IDLE: Duration = Duration::from_secs(20);
const CONTROL_WINDOW_MS: i64 = 120_000;
/// Commands older than this are stale (the device was asleep).
const STALE_COMMAND_MS: i64 = 30_000;
/// Republish the position at least this often while playing.
const REPUBLISH_MS: i64 = 15_000;
/// Tracks handed over with a transfer.
const HANDOFF_TRACKS: usize = 200;

/// Another device of this account, as the UI shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ConnectDevice {
    pub id: String,
    pub name: String,
    /// `desktop` or `mobile`.
    pub kind: String,
    pub track: Option<Track>,
    /// Position when the state was published, plus the time since (if playing).
    pub position_ms: u64,
    pub duration_ms: u64,
    pub playing: bool,
    pub volume: f32,
    pub has_next: bool,
    /// Unix ms when playback started there (0 = not playing).
    pub started_at: i64,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct ConnectInfo {
    pub device_id: String,
    pub name: String,
    pub kind: String,
    pub devices: Vec<ConnectDevice>,
}

/// The other devices changed (new list, or a new state on one of them).
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ConnectDevicesChanged(pub Vec<ConnectDevice>);

/// What a remote device can be told to do.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ConnectCommand {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Seek {
        position_ms: u64,
    },
    Volume {
        volume: f32,
    },
    /// Start these tracks (a transfer, or "play on that device").
    PlayTracks {
        tracks: Vec<Track>,
        index: u32,
        position_ms: u64,
        context: Option<PlayContext>,
    },
    /// Hand this device's playback over to `to` and pause here.
    Handoff {
        to: String,
    },
}

/// Published state (`devices.state`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct DeviceState {
    track: Option<Track>,
    position_ms: u64,
    duration_ms: u64,
    playing: bool,
    volume: f32,
    has_next: bool,
    /// Unix ms when playback started on that device (0 = not playing).
    #[serde(default)]
    started_at: i64,
}

#[derive(Debug, Deserialize)]
struct SyncReply {
    #[serde(default)]
    commands: Vec<CommandRow>,
    #[serde(default)]
    devices: Vec<DeviceRow>,
}

#[derive(Debug, Deserialize)]
struct CommandRow {
    command: Value,
    #[serde(default)]
    age_ms: i64,
}

#[derive(Debug, Deserialize)]
struct DeviceRow {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    state: Value,
    #[serde(default)]
    state_age_ms: i64,
}

#[derive(Default)]
struct Local {
    device_id: String,
    name: String,
    devices: Vec<ConnectDevice>,
    /// Last published (track id, playing, volume) and when.
    published: Option<(Option<String>, bool, u32)>,
    published_at: i64,
    published_pos: u64,
    /// Until when polling stays fast.
    fast_until: i64,
    /// This device started playing on its own: pause the others once.
    claim: bool,
    /// A remote command is being applied (its playback must not claim).
    applying_until: i64,
    was_playing: bool,
    /// Unix ms when playback started here (0 = not playing).
    play_started_at: i64,
    started: bool,
}

pub struct Connect {
    local: Mutex<Local>,
    wake: Notify,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn lock(c: &Connect) -> std::sync::MutexGuard<'_, Local> {
    c.local.lock().unwrap_or_else(|p| p.into_inner())
}

fn kind() -> &'static str {
    if cfg!(mobile) { "mobile" } else { "desktop" }
}

fn default_name() -> String {
    if cfg!(mobile) {
        return "Celular".to_owned();
    }
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|n| !n.trim().is_empty())
        .map(|n| {
            // Windows reports it in capitals ("DESKTOP-AB12"): keep it readable.
            let mut c = n.to_lowercase();
            if let Some(f) = c.get_mut(0..1) {
                f.make_ascii_uppercase();
            }
            c
        })
        .unwrap_or_else(|| "PC".to_owned())
}

fn is_playing(status: PlaybackState) -> bool {
    matches!(
        status,
        PlaybackState::Playing | PlaybackState::Buffering | PlaybackState::Loading
    )
}

fn state_of(view: &PlayerStateView, started_at: i64) -> DeviceState {
    DeviceState {
        started_at,
        track: view.current.as_ref().map(|e| e.track.clone()),
        position_ms: view.position_ms,
        duration_ms: view.duration_ms,
        playing: is_playing(view.status),
        volume: if view.muted { 0.0 } else { view.volume },
        has_next: view.has_next,
    }
}

fn device_of(row: DeviceRow) -> ConnectDevice {
    let s: DeviceState = serde_json::from_value(row.state).unwrap_or_default();
    let mut position = s.position_ms;
    if s.playing {
        position += row.state_age_ms.max(0) as u64;
        if s.duration_ms > 0 {
            position = position.min(s.duration_ms);
        }
    }
    ConnectDevice {
        id: row.id,
        name: row.name,
        kind: row.kind,
        track: s.track,
        position_ms: position,
        duration_ms: s.duration_ms,
        playing: s.playing,
        volume: s.volume,
        has_next: s.has_next,
        started_at: s.started_at,
    }
}

fn connect(app: &AppHandle) -> AppResult<Arc<Connect>> {
    app.try_state::<Arc<Connect>>()
        .map(|c| c.inner().clone())
        .ok_or_else(|| AppError::new(ErrorCode::NotReady, "connect unavailable"))
}

fn player(app: &AppHandle) -> AppResult<Arc<Player>> {
    app.try_state::<Arc<Player>>()
        .map(|p| p.inner().clone())
        .ok_or_else(|| AppError::new(ErrorCode::NotReady, "player unavailable"))
}

/// Loads (or creates) this installation's device id and name.
async fn identity(app: &AppHandle, c: &Connect) -> AppResult<()> {
    if lock(c).started {
        return Ok(());
    }
    let db = app.state::<AppState>().db().await?;
    let (id, name) = db
        .read(|conn| {
            Ok((
                sonora_library::app_state::get(conn, DEVICE_ID_KEY)?,
                sonora_library::app_state::get(conn, DEVICE_NAME_KEY)?,
            ))
        })
        .map_err(AppError::from)?;
    let id = match id {
        Some(id) => id,
        None => {
            let id = sonora_library::playlists::new_id();
            let value = id.clone();
            db.write(move |conn| sonora_library::app_state::set(conn, DEVICE_ID_KEY, &value))
                .await
                .map_err(AppError::from)?;
            id
        }
    };
    let mut l = lock(c);
    l.device_id = id;
    l.name = name.unwrap_or_else(default_name);
    l.started = true;
    Ok(())
}

/// Starts the Connect loop (runs only while signed in to the Sonora cloud).
pub fn start(app: &AppHandle) {
    let c = Arc::new(Connect {
        local: Mutex::default(),
        wake: Notify::new(),
    });
    app.manage(c.clone());
    if let Ok(p) = player(app) {
        let weak = Arc::downgrade(&c);
        p.observe(move |view: &PlayerStateView| {
            let Some(c) = weak.upgrade() else { return };
            let playing = is_playing(view.status);
            let key = (
                view.current.as_ref().map(|e| e.track.video_id.clone()),
                playing,
                (view.volume * 100.0) as u32,
            );
            let wake = {
                let mut l = lock(&c);
                // Playing by choice here (not by a remote order) takes over.
                if playing && !l.was_playing {
                    l.play_started_at = now_ms();
                    if l.applying_until < now_ms() {
                        l.claim = true;
                    }
                } else if !playing {
                    l.play_started_at = 0;
                }
                l.was_playing = playing;
                l.published.as_ref() != Some(&key)
            };
            if wake {
                c.wake.notify_one();
            }
        });
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let pace = match step(&app, &c).await {
                Ok(pace) => pace,
                Err(e) => {
                    tracing::debug!("connect: {}", e.message);
                    IDLE
                }
            };
            let _ = tokio::time::timeout(pace, c.wake.notified()).await;
        }
    });
}

/// One cycle; returns how long to wait before the next one.
async fn step(app: &AppHandle, c: &Arc<Connect>) -> AppResult<Duration> {
    let cloud = cloud(app)?;
    if cloud.user_id().is_none() {
        let mut l = lock(c);
        if !l.devices.is_empty() {
            l.devices.clear();
            let _ = ConnectDevicesChanged(Vec::new()).emit(app);
        }
        return Ok(IDLE);
    }
    identity(app, c).await?;
    let player = player(app)?;
    let view = player.state();
    let my_start = lock(c).play_started_at;
    let state = state_of(&view, my_start);
    let now = now_ms();
    let key = (
        state.track.as_ref().map(|t| t.video_id.clone()),
        state.playing,
        (view.volume * 100.0) as u32,
    );
    let (id, name, publish) = {
        let l = lock(c);
        // Expected position if nothing happened since the last publish.
        let expected = l.published_pos + (now - l.published_at).max(0) as u64;
        let jumped = state.playing && state.position_ms.abs_diff(expected) > 3000;
        let publish = l.published.as_ref() != Some(&key)
            || jumped
            || (state.playing && now - l.published_at > REPUBLISH_MS);
        (l.device_id.clone(), l.name.clone(), publish)
    };
    let state_json = if publish {
        serde_json::to_value(&state).map_err(|e| AppError::internal(e.to_string()))?
    } else {
        Value::Null
    };
    let reply = cloud
        .rpc(
            "connect_sync",
            &json!({ "dev": id, "dev_name": name, "dev_kind": kind(), "dev_state": state_json }),
        )
        .await
        .map_err(cloud_err)?;
    let reply: SyncReply =
        serde_json::from_value(reply).map_err(|e| AppError::internal(e.to_string()))?;
    let devices: Vec<ConnectDevice> = reply.devices.into_iter().map(device_of).collect();
    let (changed, claim) = {
        let mut l = lock(c);
        if publish {
            l.published = Some(key);
            l.published_at = now;
            l.published_pos = state.position_ms;
        }
        if !reply.commands.is_empty() {
            l.fast_until = now + CONTROL_WINDOW_MS;
        }
        let changed = l.devices != devices;
        l.devices.clone_from(&devices);
        (changed, std::mem::take(&mut l.claim))
    };
    if changed {
        let _ = ConnectDevicesChanged(devices.clone()).emit(app);
    }
    // Only one device plays: if another one started after this one (its
    // pause order may have been lost), this one steps back by itself.
    if state.playing
        && my_start > 0
        && devices
            .iter()
            .any(|d| d.playing && d.started_at > my_start + 1500)
    {
        tracing::info!("connect: another device took over playback, pausing here");
        player.pause();
    }
    // Only one device of the account plays: starting here pauses the others.
    if claim {
        for d in devices.iter().filter(|d| d.playing) {
            if let Err(e) = send(app, c, &d.id, &ConnectCommand::Pause).await {
                tracing::debug!("connect: cannot pause {}: {}", d.name, e.message);
            }
        }
    }
    for row in reply.commands {
        if row.age_ms > STALE_COMMAND_MS {
            continue;
        }
        match serde_json::from_value::<ConnectCommand>(row.command) {
            Ok(cmd) => apply(app, c, &player, cmd).await,
            Err(e) => tracing::debug!("connect: unknown command: {e}"),
        }
    }
    let fast = lock(c).fast_until > now_ms();
    Ok(if devices.is_empty() {
        IDLE
    } else if fast {
        FAST
    } else {
        ONLINE
    })
}

async fn apply(app: &AppHandle, c: &Arc<Connect>, player: &Arc<Player>, cmd: ConnectCommand) {
    // Playback started by a remote order must not pause the sender.
    lock(c).applying_until = now_ms() + 5000;
    match cmd {
        ConnectCommand::Play => player.resume(),
        ConnectCommand::Pause => player.pause(),
        ConnectCommand::Toggle => player.toggle(),
        ConnectCommand::Next => player.next(),
        ConnectCommand::Previous => player.previous(),
        ConnectCommand::Seek { position_ms } => player.seek(position_ms),
        ConnectCommand::Volume { volume } => player.set_volume(volume),
        ConnectCommand::PlayTracks {
            tracks,
            index,
            position_ms,
            context,
        } => {
            if !tracks.is_empty() {
                player.play_at(
                    context.unwrap_or(PlayContext::Tracks),
                    tracks,
                    index as usize,
                    position_ms,
                );
            }
        }
        ConnectCommand::Handoff { to } => {
            if let Err(e) = hand_off(app, c, player, &to).await {
                tracing::warn!("connect: handoff failed: {}", e.message);
            }
        }
    }
    c.wake.notify_one();
}

/// Sends this device's track, queue and position to `to` and pauses here.
async fn hand_off(
    app: &AppHandle,
    c: &Arc<Connect>,
    player: &Arc<Player>,
    to: &str,
) -> AppResult<()> {
    let view = player.state();
    let queue = player.queue_page(0, HANDOFF_TRACKS);
    let Some(current) = queue.current.clone() else {
        return Err(AppError::new(ErrorCode::InvalidInput, "nothing is playing"));
    };
    let tracks: Vec<Track> = std::iter::once(current)
        .chain(queue.next_up)
        .chain(queue.next_from_context)
        .take(HANDOFF_TRACKS)
        .map(|e| e.track)
        .collect();
    let cmd = ConnectCommand::PlayTracks {
        tracks,
        index: 0,
        position_ms: view.position_ms,
        context: queue.context,
    };
    send(app, c, to, &cmd).await?;
    player.pause();
    Ok(())
}

async fn send(app: &AppHandle, c: &Arc<Connect>, to: &str, cmd: &ConnectCommand) -> AppResult<()> {
    let cloud = cloud(app)?;
    let me = cloud
        .user_id()
        .ok_or_else(|| cloud_err(sonora_cloud::CloudError::NotSignedIn))?;
    let from = lock(c).device_id.clone();
    let command = serde_json::to_value(cmd).map_err(|e| AppError::internal(e.to_string()))?;
    cloud
        .insert(
            "device_commands",
            &json!({ "user_id": me, "target_device": to, "from_device": from, "command": command }),
        )
        .await
        .map_err(cloud_err)?;
    let mut l = lock(c);
    l.fast_until = now_ms() + CONTROL_WINDOW_MS;
    drop(l);
    c.wake.notify_one();
    Ok(())
}

// ------------------------------------------------------------------ commands

/// The other devices as last seen (empty when Connect is off).
#[cfg_attr(not(target_os = "android"), allow(dead_code))] // the phone's notification
pub fn devices(app: &AppHandle) -> Vec<ConnectDevice> {
    connect(app)
        .map(|c| lock(&c).devices.clone())
        .unwrap_or_default()
}

/// The other device playing right now (the one that started last).
#[cfg_attr(not(target_os = "android"), allow(dead_code))] // the phone's notification
pub fn playing_elsewhere(devices: &[ConnectDevice]) -> Option<&ConnectDevice> {
    devices
        .iter()
        .filter(|d| d.playing && d.track.is_some())
        .max_by_key(|d| d.started_at)
}

pub async fn info(app: &AppHandle) -> AppResult<ConnectInfo> {
    let c = connect(app)?;
    identity(app, &c).await?;
    let l = lock(&c);
    Ok(ConnectInfo {
        device_id: l.device_id.clone(),
        name: l.name.clone(),
        kind: kind().to_owned(),
        devices: l.devices.clone(),
    })
}

/// Sends a command to another device of this account.
pub async fn command(app: &AppHandle, device_id: &str, cmd: ConnectCommand) -> AppResult<()> {
    let c = connect(app)?;
    identity(app, &c).await?;
    send(app, &c, device_id, &cmd).await
}

/// "Play here": asks `device_id` to hand its playback over to this device.
pub async fn transfer_here(app: &AppHandle, device_id: &str) -> AppResult<()> {
    let c = connect(app)?;
    identity(app, &c).await?;
    let me = lock(&c).device_id.clone();
    send(app, &c, device_id, &ConnectCommand::Handoff { to: me }).await
}

/// Sends what plays here to `device_id` and pauses here.
pub async fn transfer_to(app: &AppHandle, device_id: &str) -> AppResult<()> {
    let c = connect(app)?;
    identity(app, &c).await?;
    let player = player(app)?;
    hand_off(app, &c, &player, device_id).await
}

pub async fn set_name(app: &AppHandle, name: &str) -> AppResult<()> {
    let c = connect(app)?;
    identity(app, &c).await?;
    let name = name.trim().chars().take(40).collect::<String>();
    if name.is_empty() {
        return Err(AppError::new(ErrorCode::InvalidInput, "empty name"));
    }
    let db = app.state::<AppState>().db().await?;
    let value = name.clone();
    db.write(move |conn| sonora_library::app_state::set(conn, DEVICE_NAME_KEY, &value))
        .await
        .map_err(AppError::from)?;
    lock(&c).name = name;
    c.wake.notify_one();
    Ok(())
}

/// Marks this device offline right away (on exit).
pub async fn leave(app: &AppHandle) {
    let Ok(c) = connect(app) else { return };
    let id = lock(&c).device_id.clone();
    let Ok(cloud) = cloud(app) else { return };
    if id.is_empty() || cloud.user_id().is_none() {
        return;
    }
    let _ = cloud.rpc("connect_leave", &json!({ "dev": id })).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_use_a_type_tag() {
        let v = serde_json::to_value(ConnectCommand::Seek { position_ms: 5 }).unwrap();
        assert_eq!(v, json!({ "type": "seek", "position_ms": 5 }));
        let back: ConnectCommand = serde_json::from_value(json!({ "type": "next" })).unwrap();
        assert!(matches!(back, ConnectCommand::Next));
    }

    #[test]
    fn remote_position_advances_only_while_playing() {
        let row = |playing: bool| DeviceRow {
            id: "d".into(),
            name: "PC".into(),
            kind: "desktop".into(),
            state: json!({ "position_ms": 1000, "duration_ms": 5000, "playing": playing,
                           "volume": 0.5, "has_next": true, "track": null }),
            state_age_ms: 9000,
        };
        assert_eq!(device_of(row(false)).position_ms, 1000);
        // Clamped to the duration.
        assert_eq!(device_of(row(true)).position_ms, 5000);
    }
}
