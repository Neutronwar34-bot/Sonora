//! Bridges the player and the OS media session (media keys, system widget).

use std::sync::{Arc, Mutex};

use sonora_audio::PlaybackState;
use sonora_integrations::media::{MediaCommand, MediaSession, NowPlaying, Status};
use tauri::{AppHandle, Manager};

use crate::player::Player;
use crate::state::AppState;

/// Cover size for the system widget.
const COVER_PX: u32 = 512;

fn handle_command(app: &AppHandle, cmd: MediaCommand) {
    tracing::debug!(?cmd, "media command from the OS");
    let Some(player) = app.try_state::<Arc<Player>>() else {
        return;
    };
    let player = player.inner().clone();
    match cmd {
        MediaCommand::Play => player.resume(),
        MediaCommand::Pause | MediaCommand::Stop => player.pause(),
        MediaCommand::Toggle => player.toggle(),
        MediaCommand::Next => player.next(),
        MediaCommand::Previous => player.previous(),
        MediaCommand::SeekBy(delta) => {
            let pos = player.state().position_ms as i64;
            player.seek((pos + delta).max(0) as u64);
        }
        MediaCommand::SetPosition(ms) => player.seek(ms),
    }
}

#[cfg(windows)]
fn main_hwnd(app: &AppHandle) -> Option<usize> {
    let window = app.get_webview_window("main")?;
    window.hwnd().ok().map(|h| h.0 as usize)
}

#[cfg(not(windows))]
fn main_hwnd(_app: &AppHandle) -> Option<usize> {
    None
}

/// Starts the media session and keeps it in sync with the player.
pub fn start(app: &AppHandle) {
    let handle = app.clone();
    let session = match MediaSession::start(main_hwnd(app), move |cmd| {
        handle_command(&handle, cmd);
    }) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            tracing::warn!("system media controls unavailable: {e}");
            return;
        }
    };
    let last_track: Arc<Mutex<Option<String>>> = Arc::default();
    let app2 = app.clone();
    let session2 = session.clone();
    let Some(player) = app.try_state::<Arc<Player>>() else {
        return;
    };
    player.observe(move |view| {
        let status = match view.status {
            PlaybackState::Playing | PlaybackState::Buffering | PlaybackState::Loading => {
                Status::Playing
            }
            PlaybackState::Paused => Status::Paused,
            PlaybackState::Stopped => Status::Stopped,
        };
        let track = view.current.as_ref().map(|e| e.track.clone());
        let id = track.as_ref().map(|t| t.video_id.clone());
        let changed = {
            let mut last = last_track.lock().unwrap_or_else(|p| p.into_inner());
            let changed = *last != id;
            last.clone_from(&id);
            changed
        };
        if changed {
            match track {
                None => session2.set_now_playing(None),
                Some(t) => {
                    let mut now = NowPlaying {
                        title: t.title.clone(),
                        artist: t.artist_names(),
                        album: t.album.as_ref().map(|a| a.title.clone()),
                        cover_url: None,
                        duration_ms: t.duration_ms.or(Some(view.duration_ms)).filter(|d| *d > 0),
                    };
                    let session = session2.clone();
                    let app = app2.clone();
                    let thumb = t.thumbnail.map(|th| th.url);
                    tauri::async_runtime::spawn(async move {
                        // The widget shows the cover from the local image cache.
                        let images = app.state::<AppState>().images.clone();
                        if let (Some(images), Some(url)) = (images, thumb) {
                            now.cover_url = match images.file(&url, COVER_PX).await {
                                Ok(path) => Some(format!("file://{}", path.to_string_lossy())),
                                Err(_) => Some(url),
                            };
                        }
                        session.set_now_playing(Some(now));
                    });
                }
            }
        }
        session2.set_status(status, Some(view.position_ms));
    });
    // Publish the restored state right away (it was emitted before we listened).
    player.emit_state();
    app.manage(session);
}
