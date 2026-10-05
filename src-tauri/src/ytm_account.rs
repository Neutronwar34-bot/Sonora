//! YouTube Music account (docs/specs/settings.md, "Cuentas y servicios"):
//! sign in by pasting the browser's cookies or in a login window, keep the
//! cookies in the keychain, import likes and library playlists (at sign-in,
//! then every 6 hours) and send likes made in Sonora back.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use sonora_common::Track;
use sonora_common::settings::SettingsPatch;
use sonora_ytm::auth::Session;
use sonora_ytm::{Rating, Ytm};
use specta::Type;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_specta::Event;

use crate::events::{LibraryChanged, LibraryScope};
use crate::secrets;
use crate::state::AppState;

const SYNC_EVERY: Duration = Duration::from_secs(6 * 3600);
const FIRST_SYNC_DELAY: Duration = Duration::from_secs(60);
/// Liked songs imported at most (pages of ~100).
const MAX_LIKES: usize = 5000;
/// Tracks per imported playlist at most.
const MAX_PLAYLIST_TRACKS: usize = 5000;
const LOGIN_WINDOW: &str = "ytm-login";
const LOGIN_URL: &str = "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Default, Serialize, Type)]
pub struct YtmSyncReport {
    pub likes_added: u32,
    pub playlists_imported: u32,
    pub tracks_added: u32,
    /// Subscribed artists followed here for the first time (release alerts).
    pub artists_followed: u32,
}

static SYNCING: AtomicBool = AtomicBool::new(false);

fn ytm(app: &AppHandle) -> Result<Ytm, String> {
    app.state::<AppState>()
        .ytm
        .clone()
        .ok_or_else(|| "catalog client unavailable".to_owned())
}

/// Restores the saved session (at startup).
pub fn restore(ytm: &Ytm) {
    if let Some(cookie) = secrets::get(secrets::YTM_COOKIE) {
        match Session::from_cookie_header(&cookie) {
            Ok(s) => ytm.client().set_session(Some(s)),
            Err(e) => tracing::warn!("saved YouTube Music session is unusable: {e}"),
        }
    }
}

async fn save_user(app: &AppHandle, user: Option<String>) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut accounts = state
        .settings
        .lock()
        .map_err(|_| "settings lock poisoned".to_owned())?
        .accounts
        .clone();
    accounts.ytm_user = user;
    let patch = SettingsPatch {
        accounts: Some(accounts),
        ..SettingsPatch::default()
    };
    crate::commands::settings::settings_set(app.clone(), state, patch)
        .await
        .map(drop)
        .map_err(|e| e.message)
}

/// Checks `session` with YouTube Music, then keeps it. Returns the account name.
pub async fn sign_in(app: &AppHandle, session: Session) -> Result<String, String> {
    let ytm = ytm(app)?;
    let previous = ytm.client().session();
    ytm.client().set_session(Some(session.clone()));
    let name = match ytm.account_name().await {
        Ok(n) => n,
        Err(e) => {
            ytm.client().set_session(previous);
            return Err(e.to_string());
        }
    };
    secrets::set(secrets::YTM_COOKIE, session.cookie()).map_err(|e| e.message)?;
    save_user(app, Some(name.clone())).await?;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = sync(&app).await {
            tracing::warn!("YouTube Music sync failed: {e}");
        }
    });
    Ok(name)
}

pub async fn sign_out(app: &AppHandle) -> Result<(), String> {
    ytm(app)?.client().set_session(None);
    secrets::delete(secrets::YTM_COOKIE);
    save_user(app, None).await
}

/// Opens Google's sign-in page in a window and waits for the music.youtube.com
/// cookies; the window closes by itself once signed in.
pub async fn sign_in_window(app: &AppHandle) -> Result<String, String> {
    if let Some(w) = app.get_webview_window(LOGIN_WINDOW) {
        let _ = w.set_focus();
        return Err("the sign-in window is already open".into());
    }
    let url = LOGIN_URL.parse().map_err(|e| format!("{e}"))?;
    let window = WebviewWindowBuilder::new(app, LOGIN_WINDOW, WebviewUrl::External(url))
        .title("YouTube Music")
        .inner_size(480.0, 720.0)
        .build()
        .map_err(|e| e.to_string())?;
    let music: tauri::Url = "https://music.youtube.com/"
        .parse()
        .map_err(|e| format!("{e}"))?;
    let started = Instant::now();
    loop {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        if app.get_webview_window(LOGIN_WINDOW).is_none() {
            return Err("the sign-in window was closed".into());
        }
        if started.elapsed() > LOGIN_TIMEOUT {
            let _ = window.close();
            return Err("sign-in timed out".into());
        }
        // Called off the main thread (it can deadlock there on Windows).
        let cookies = match window.cookies_for_url(music.clone()) {
            Ok(c) => c,
            Err(e) => {
                tracing::debug!("cannot read login cookies: {e}");
                continue;
            }
        };
        let pairs: Vec<(String, String)> = cookies
            .iter()
            .map(|c| (c.name().to_owned(), c.value().to_owned()))
            .collect();
        let has_sapisid = pairs
            .iter()
            .any(|(k, _)| k == "SAPISID" || k == "__Secure-3PAPISID");
        if !has_sapisid {
            continue;
        }
        let session = Session::from_pairs(pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .map_err(|e| e.to_string())?;
        let _ = window.close();
        return sign_in(app, session).await;
    }
}

fn changed(app: &AppHandle, scope: LibraryScope) {
    let event = LibraryChanged {
        scope,
        playlist_id: None,
    };
    if let Err(e) = event.emit(app) {
        tracing::debug!("cannot emit library change: {e}");
    }
}

/// Follows a playlist's continuations up to `max` tracks.
async fn all_tracks(ytm: &Ytm, first: sonora_common::Playlist, max: usize) -> Vec<Track> {
    let mut tracks = first.tracks;
    let mut next = first.continuation;
    while let Some(token) = next {
        if tracks.len() >= max {
            break;
        }
        match ytm.get_playlist_continuation(&token).await {
            Ok(page) => {
                tracks.extend(page.tracks);
                next = page.continuation;
            }
            Err(e) => {
                tracing::debug!("playlist continuation failed: {e}");
                break;
            }
        }
    }
    tracks.truncate(max);
    tracks
}

/// Imports likes (only adds) and library playlists (new ones, and new tracks
/// of those already imported).
pub async fn sync(app: &AppHandle) -> Result<YtmSyncReport, String> {
    let ytm = ytm(app)?;
    if !ytm.client().has_session() {
        return Err("not signed in".into());
    }
    if SYNCING.swap(true, Ordering::AcqRel) {
        return Err("a sync is already running".into());
    }
    let result = sync_inner(app, &ytm).await;
    SYNCING.store(false, Ordering::Release);
    if let Ok(r) = &result {
        tracing::info!(
            likes = r.likes_added,
            playlists = r.playlists_imported,
            tracks = r.tracks_added,
            "YouTube Music library synced"
        );
    }
    result
}

async fn sync_inner(app: &AppHandle, ytm: &Ytm) -> Result<YtmSyncReport, String> {
    let db = app.state::<AppState>().db().await.map_err(|e| e.message)?;
    let mut report = YtmSyncReport::default();

    let liked = ytm.get_liked_songs().await.map_err(|e| e.to_string())?;
    let liked = all_tracks(ytm, liked, MAX_LIKES).await;
    let have: std::collections::HashSet<String> = db
        .read(sonora_library::likes::liked_ids)
        .map_err(|e| e.to_string())?
        .into_iter()
        .collect();
    // Likes already known as YouTube Music's own need nothing.
    let marked: std::collections::HashSet<String> = db
        .read(|c| {
            sonora_library::origins::ids(
                c,
                sonora_library::origins::LIKE,
                sonora_library::origins::YTM,
            )
        })
        .map_err(|e| e.to_string())?
        .into_iter()
        .collect();
    let new: Vec<Track> = liked
        .into_iter()
        .filter(|t| !marked.contains(&t.video_id))
        .collect();
    report.likes_added = new.iter().filter(|t| !have.contains(&t.video_id)).count() as u32;
    if !new.is_empty() {
        // Oldest first, so the newest like ends up on top.
        db.write(move |c| {
            for t in new.iter().rev() {
                sonora_library::likes::set_liked_on(c, t, sonora_library::origins::YTM, true)?;
            }
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())?;
        changed(app, LibraryScope::Likes);
    }

    let lists = ytm
        .get_library_playlists()
        .await
        .map_err(|e| e.to_string())?;
    for summary in lists {
        let first = match ytm.get_playlist(&summary.id).await {
            Ok(p) => p,
            Err(e) => {
                tracing::debug!(playlist = summary.id, "cannot read playlist: {e}");
                continue;
            }
        };
        let (title, description) = (first.title.clone(), first.description.clone());
        let tracks = all_tracks(ytm, first, MAX_PLAYLIST_TRACKS).await;
        let id = summary.id.clone();
        let existed = db
            .read({
                let id = id.clone();
                move |c| sonora_library::playlists::find_by_remote(c, &id)
            })
            .map_err(|e| e.to_string())?
            .is_some();
        let (local_id, added) = db
            .write(move |c| {
                sonora_library::playlists::sync_remote(
                    c,
                    &id,
                    &title,
                    description.as_deref(),
                    &tracks,
                )
            })
            .await
            .map_err(|e| e.to_string())?;
        if !existed {
            report.playlists_imported += 1;
        }
        report.tracks_added += added.len() as u32;
        keep_downloaded(app, &db, &local_id, added).await;
    }
    if report.playlists_imported > 0 || report.tracks_added > 0 {
        changed(app, LibraryScope::Playlists);
    }
    // Subscriptions: followed here too, so their releases are announced.
    match ytm.get_library_artists().await {
        Ok(artists) if !artists.is_empty() => {
            let added = db
                .write(move |c| {
                    let mut n = 0u32;
                    for a in &artists {
                        let was =
                            sonora_library::origins::of(c, sonora_library::origins::ARTIST, &a.id)?;
                        sonora_library::collection::set_artist_followed_on(
                            c,
                            a,
                            sonora_library::origins::YTM,
                            true,
                        )?;
                        if was.is_empty() {
                            n += 1;
                        }
                    }
                    Ok(n)
                })
                .await
                .map_err(|e| e.to_string())?;
            report.artists_followed = added;
            if added > 0 {
                changed(app, LibraryScope::Artists);
            }
        }
        Ok(_) => {}
        Err(e) => tracing::debug!("YouTube Music subscriptions not read: {e}"),
    }
    Ok(report)
}

/// New tracks of a "keep downloaded" playlist are queued for download.
async fn keep_downloaded(
    app: &AppHandle,
    db: &sonora_library::Database,
    id: &str,
    added: Vec<Track>,
) {
    if added.is_empty() {
        return;
    }
    let pid = id.to_owned();
    let keep = db
        .read(move |c| sonora_library::playlists::keeps_downloaded(c, &pid))
        .unwrap_or(false);
    let Some(downloader) = app.try_state::<std::sync::Arc<crate::downloads::Downloader>>() else {
        return;
    };
    if !keep {
        return;
    }
    let collection = format!("playlist:{id}");
    let items = added
        .into_iter()
        .map(|track| sonora_library::downloads::NewDownload {
            track,
            track_no: None,
            album_artist: None,
            collection: Some(collection.clone()),
        })
        .collect();
    let state = app.state::<AppState>();
    if let Err(e) = crate::commands::downloads::enqueue(app, &state, &downloader, items).await {
        tracing::warn!("cannot queue synced playlist downloads: {e}");
    }
}

/// Sends a like made in Sonora to YouTube Music (when signed in; best effort).
///
/// Only likes travel: an unlike in Sonora stays in Sonora. Sonora never
/// removes anything from the user's accounts (a bulk unlike or a sync bug
/// must not be able to wipe years of likes there).
pub fn push_like(app: &AppHandle, video_id: String, liked: bool) {
    if !liked {
        return;
    }
    let Ok(ytm) = ytm(app) else { return };
    if !ytm.client().has_session() || video_id.starts_with("local:") {
        return;
    }
    tauri::async_runtime::spawn(async move {
        if let Err(e) = ytm.rate_song(&video_id, Rating::Like).await {
            tracing::warn!(video_id, "like not sent to YouTube Music: {e}");
        }
    });
}

/// Likes many songs on YouTube Music in the background, gently paced.
pub fn push_likes(app: &AppHandle, video_ids: Vec<String>) {
    let Ok(ytm) = ytm(app) else { return };
    if !ytm.client().has_session() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let mut failed = 0usize;
        for id in video_ids.iter().filter(|v| !v.starts_with("local:")) {
            if let Err(e) = ytm.rate_song(id, Rating::Like).await {
                failed += 1;
                tracing::debug!(video_id = id, "like not sent to YouTube Music: {e}");
            }
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        }
        tracing::info!(
            sent = video_ids.len() - failed,
            failed,
            "likes copied to YouTube Music"
        );
    });
}

/// Syncs a minute after startup, then every 6 hours, while signed in.
/// Wait after the last edit of a playlist before sending it to YouTube Music.
const PLAYLIST_PUSH_DELAY: Duration = Duration::from_secs(30);

/// Songs added in Sonora to a playlist that also lives on YouTube Music are
/// sent there too (an automatic export that only adds what is missing),
/// half a minute after the last edit.
fn follow_playlists(app: &AppHandle) {
    let pending: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, Instant>>> =
        std::sync::Arc::default();
    let queue = pending.clone();
    LibraryChanged::listen(app, move |e| {
        let e = e.payload;
        if e.scope != LibraryScope::PlaylistItems {
            return;
        }
        let Some(id) = e.playlist_id else { return };
        if let Ok(mut q) = queue.lock() {
            q.insert(id, Instant::now());
        }
    });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(10)).await;
            let due: Vec<String> = match pending.lock() {
                Ok(mut q) => {
                    let ready: Vec<String> = q
                        .iter()
                        .filter(|(_, at)| at.elapsed() >= PLAYLIST_PUSH_DELAY)
                        .map(|(id, _)| id.clone())
                        .collect();
                    for id in &ready {
                        q.remove(id);
                    }
                    ready
                }
                Err(_) => Vec::new(),
            };
            if due.is_empty() || !ytm(&app).is_ok_and(|y| y.client().has_session()) {
                continue;
            }
            let Ok(db) = app.state::<AppState>().db().await else {
                continue;
            };
            for id in due {
                let pid = id.clone();
                let info = db
                    .read(move |c| sonora_library::playlists::get(c, &pid))
                    .ok()
                    .flatten();
                let Some(info) = info
                    .filter(|p| p.remote_ytm_id.is_some() && p.origins.iter().any(|o| o == "ytm"))
                else {
                    continue;
                };
                if let Err(e) =
                    crate::sync_jobs::start(&app, "export", "ytm", &info.id, &info.name, true).await
                {
                    tracing::debug!(playlist = info.name, "not sent to YouTube Music: {e}");
                }
            }
        }
    });
}

pub fn start(app: AppHandle) {
    follow_playlists(&app);
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_SYNC_DELAY).await;
        loop {
            let signed_in = ytm(&app).is_ok_and(|y| y.client().has_session());
            let offline = app
                .state::<AppState>()
                .settings
                .lock()
                .is_ok_and(|s| s.storage.offline_mode);
            if signed_in
                && !offline
                && let Err(e) = sync(&app).await
            {
                tracing::warn!("YouTube Music sync failed: {e}");
            }
            tokio::time::sleep(SYNC_EVERY).await;
        }
    });
}
