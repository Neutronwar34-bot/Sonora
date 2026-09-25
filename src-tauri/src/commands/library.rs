//! Library commands (see `docs/specs/library.md`).

use sonora_common::{AlbumSummary, ArtistSummary, Track};
use sonora_library::collection;
use tauri::State;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Instant local search (FTS5) over the library, best matches first.
#[tauri::command]
#[specta::specta]
pub async fn lib_search(
    state: State<'_, AppState>,
    query: String,
    limit: u32,
) -> AppResult<Vec<Track>> {
    let db = state.db().await?;
    Ok(tauri::async_runtime::spawn_blocking(move || {
        db.read(|c| sonora_library::search::search_local(c, &query, limit))
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))??)
}

async fn read<R: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(&sonora_library::Connection) -> sonora_library::Result<R> + Send + 'static,
) -> AppResult<R> {
    let db = state.db().await?;
    Ok(tauri::async_runtime::spawn_blocking(move || db.read(f))
        .await
        .map_err(|e| AppError::internal(e.to_string()))??)
}

/// Saves or un-saves an album in the library.
#[tauri::command]
#[specta::specta]
pub async fn lib_album_set_saved(
    state: State<'_, AppState>,
    album: AlbumSummary,
    playlist_id: Option<String>,
    saved: bool,
) -> AppResult<()> {
    let db = state.db().await?;
    Ok(db
        .write(move |c| collection::set_album_saved(c, &album, playlist_id.as_deref(), saved))
        .await?)
}

#[tauri::command]
#[specta::specta]
pub async fn lib_album_is_saved(state: State<'_, AppState>, id: String) -> AppResult<bool> {
    read(&state, move |c| collection::is_album_saved(c, &id)).await
}

/// Follows or unfollows an artist.
#[tauri::command]
#[specta::specta]
pub async fn lib_artist_set_followed(
    state: State<'_, AppState>,
    artist: ArtistSummary,
    followed: bool,
) -> AppResult<()> {
    let db = state.db().await?;
    Ok(db
        .write(move |c| collection::set_artist_followed(c, &artist, followed))
        .await?)
}

#[tauri::command]
#[specta::specta]
pub async fn lib_artist_is_followed(state: State<'_, AppState>, id: String) -> AppResult<bool> {
    read(&state, move |c| collection::is_artist_followed(c, &id)).await
}
