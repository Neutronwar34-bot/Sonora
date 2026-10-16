//! Discovery commands: generated playlists and new releases for the home view.

use sonora_common::{AlbumSummary, Track};
use sonora_library::playlists::PlaylistInfo;
use tauri::State;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Daily mixes, weekly discovery and release radar (read-only playlists).
#[tauri::command]
#[specta::specta]
pub async fn discovery_mixes(state: State<'_, AppState>) -> AppResult<Vec<PlaylistInfo>> {
    crate::discovery::system_playlists(&state)
        .await
        .map_err(AppError::internal)
}

/// Releases from followed and most played artists, first seen in the last two weeks.
#[tauri::command]
#[specta::specta]
pub async fn discovery_new_releases(state: State<'_, AppState>) -> AppResult<Vec<AlbumSummary>> {
    crate::discovery::new_releases(&state)
        .await
        .map_err(AppError::internal)
}

/// "Recommended songs" under a playlist; `round` asks for other ones.
#[tauri::command]
#[specta::specta]
pub async fn playlist_recommendations(
    state: State<'_, AppState>,
    playlist_id: String,
    round: u32,
) -> AppResult<Vec<Track>> {
    crate::discovery::playlist_recommendations(&state, &playlist_id, round)
        .await
        .map_err(AppError::internal)
}

/// "Refresh" on the weekly discovery. Returns its number of songs.
#[tauri::command]
#[specta::specta]
pub async fn discovery_refresh_weekly(app: tauri::AppHandle) -> AppResult<u32> {
    crate::discovery::refresh_weekly(&app)
        .await
        .map(|n| n as u32)
        .map_err(AppError::internal)
}

/// Genres the listener plays, heaviest first (Explore orders its genres by it).
#[tauri::command]
#[specta::specta]
pub async fn taste_genres(app: tauri::AppHandle) -> AppResult<Vec<crate::taste::GenreWeight>> {
    crate::taste::genres(&app).await
}

/// "For you" shelves built from the listener's taste.
#[tauri::command]
#[specta::specta]
pub async fn taste_for_you(
    app: tauri::AppHandle,
    refresh: bool,
) -> AppResult<Vec<crate::taste::ForYouShelf>> {
    crate::taste::for_you(&app, refresh).await
}

/// Says a DJ line with the system's voice (Android: its WebView can't).
#[tauri::command]
#[specta::specta]
pub async fn dj_speak(text: String, spanish: bool) -> AppResult<()> {
    #[cfg(target_os = "android")]
    {
        tauri::async_runtime::spawn_blocking(move || crate::android_media::speak(&text, spanish))
            .await
            .map_err(|e| crate::error::AppError::internal(e.to_string()))?
            .map_err(|e| crate::error::AppError::internal(e.to_string()))?;
    }
    #[cfg(not(target_os = "android"))]
    let _ = (text, spanish);
    Ok(())
}

/// Asks the DJ for a set ("algo tranquilo", "rock de los 2000"...; empty:
/// "for you"). `local` is the listener's clock (greetings, "in June").
#[tauri::command]
#[specta::specta]
pub async fn dj_request(
    app: tauri::AppHandle,
    text: String,
    local: crate::dj::LocalNow,
) -> AppResult<crate::dj::DjSet> {
    crate::dj::request(&app, &text, local).await
}
