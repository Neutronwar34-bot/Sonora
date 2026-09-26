use sonora_common::{Album, AlbumSummary, Artist, BrowseLink, Playlist, WatchSeed};
use sonora_ytm::{PlaylistPage, SearchFilter, SearchPage, Suggestions, WatchPlaylist};
use tauri::State;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::state::AppState;

fn ytm(state: &AppState) -> AppResult<&sonora_ytm::Ytm> {
    state
        .ytm
        .as_ref()
        .ok_or_else(|| AppError::new(ErrorCode::NotReady, "catalog client unavailable"))
}

/// Searches YouTube Music. Pass the previous page's `continuation` to get the
/// next page of a filtered search.
#[tauri::command]
#[specta::specta]
pub async fn ytm_search(
    state: State<'_, AppState>,
    query: String,
    filter: Option<SearchFilter>,
    continuation: Option<String>,
) -> AppResult<SearchPage> {
    if query.trim().is_empty() {
        return Ok(SearchPage::default());
    }
    Ok(ytm(&state)?
        .search(&query, filter, continuation.as_deref())
        .await?)
}

/// Autocomplete for the search box.
#[tauri::command]
#[specta::specta]
pub async fn ytm_suggestions(state: State<'_, AppState>, query: String) -> AppResult<Suggestions> {
    if query.trim().is_empty() {
        return Ok(Suggestions::default());
    }
    Ok(ytm(&state)?.suggestions(&query).await?)
}

/// Artist page.
#[tauri::command]
#[specta::specta]
pub async fn ytm_artist(state: State<'_, AppState>, id: String) -> AppResult<Artist> {
    Ok(ytm(&state)?.get_artist(&id).await?)
}

/// Full album or singles list behind an artist page link.
#[tauri::command]
#[specta::specta]
pub async fn ytm_artist_albums(
    state: State<'_, AppState>,
    link: BrowseLink,
) -> AppResult<Vec<AlbumSummary>> {
    Ok(ytm(&state)?.get_artist_albums(&link).await?)
}

/// Album page with its tracks.
#[tauri::command]
#[specta::specta]
pub async fn ytm_album(state: State<'_, AppState>, id: String) -> AppResult<Album> {
    Ok(ytm(&state)?.get_album(&id).await?)
}

/// First page of a playlist; fetch the rest with `ytm_playlist_continuation`.
#[tauri::command]
#[specta::specta]
pub async fn ytm_playlist(state: State<'_, AppState>, id: String) -> AppResult<Playlist> {
    Ok(ytm(&state)?.get_playlist(&id).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn ytm_playlist_continuation(
    state: State<'_, AppState>,
    token: String,
) -> AppResult<PlaylistPage> {
    Ok(ytm(&state)?.get_playlist_continuation(&token).await?)
}

/// "Up next" or radio for a seed. Pass `continuation` (same seed) for more.
#[tauri::command]
#[specta::specta]
pub async fn ytm_watch_playlist(
    state: State<'_, AppState>,
    seed: WatchSeed,
    radio: bool,
    continuation: Option<String>,
) -> AppResult<WatchPlaylist> {
    Ok(ytm(&state)?
        .get_watch_playlist(&seed, radio, continuation.as_deref())
        .await?)
}

/// Home shelves (cached one hour, revalidated in the background).
#[tauri::command]
#[specta::specta]
pub async fn ytm_home(state: State<'_, AppState>) -> AppResult<sonora_ytm::HomePage> {
    Ok(ytm(&state)?.get_home().await?)
}
