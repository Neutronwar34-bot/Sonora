//! Discovery commands: generated playlists and new releases for the home view.

use sonora_common::AlbumSummary;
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
