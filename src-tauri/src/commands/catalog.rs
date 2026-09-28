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
    // New searches (not "more results") go to the search history.
    if continuation.is_none()
        && let Ok(db) = state.db().await
    {
        let q = query.clone();
        db.write_detached(move |c| sonora_library::search_history::record(c, &q));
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

/// Charts for the country set in Region.
#[tauri::command]
#[specta::specta]
pub async fn ytm_charts(state: State<'_, AppState>) -> AppResult<sonora_ytm::HomePage> {
    Ok(ytm(&state)?.get_charts().await?)
}

/// New albums, singles and videos.
#[tauri::command]
#[specta::specta]
pub async fn ytm_new_releases(state: State<'_, AppState>) -> AppResult<sonora_ytm::HomePage> {
    Ok(ytm(&state)?.get_new_releases().await?)
}

/// Mood and genre categories.
#[tauri::command]
#[specta::specta]
pub async fn ytm_mood_categories(
    state: State<'_, AppState>,
) -> AppResult<Vec<sonora_ytm::MoodSection>> {
    Ok(ytm(&state)?.get_mood_categories().await?)
}

/// Playlists of one mood or genre.
#[tauri::command]
#[specta::specta]
pub async fn ytm_mood_playlists(
    state: State<'_, AppState>,
    params: String,
) -> AppResult<sonora_ytm::HomePage> {
    Ok(ytm(&state)?.get_mood_playlists(&params).await?)
}

/// Home shelves (cached one hour, revalidated in the background).
#[tauri::command]
#[specta::specta]
pub async fn ytm_home(state: State<'_, AppState>) -> AppResult<sonora_ytm::HomePage> {
    Ok(ytm(&state)?.get_home().await?)
}

/// Signs in to YouTube Music with the `cookie` header copied from the browser.
/// Returns the account name.
#[tauri::command]
#[specta::specta]
pub async fn ytm_sign_in_cookies(app: tauri::AppHandle, cookies: String) -> AppResult<String> {
    let session = sonora_ytm::auth::Session::from_cookie_header(&cookies)
        .map_err(|e| AppError::new(ErrorCode::InvalidInput, e.to_string()))?;
    crate::ytm_account::sign_in(&app, session)
        .await
        .map_err(|e| AppError::new(ErrorCode::Network, e))
}

/// Signs in to YouTube Music in a login window. Returns the account name.
#[tauri::command]
#[specta::specta]
pub async fn ytm_sign_in_window(app: tauri::AppHandle) -> AppResult<String> {
    crate::ytm_account::sign_in_window(&app)
        .await
        .map_err(|e| AppError::new(ErrorCode::Network, e))
}

#[tauri::command]
#[specta::specta]
pub async fn ytm_sign_out(app: tauri::AppHandle) -> AppResult<()> {
    crate::ytm_account::sign_out(&app)
        .await
        .map_err(AppError::internal)
}

/// Connects Spotify in the browser (OAuth PKCE). Returns the account name.
#[tauri::command]
#[specta::specta]
pub async fn spotify_sign_in(app: tauri::AppHandle) -> AppResult<String> {
    crate::spotify_account::sign_in(&app)
        .await
        .map_err(|e| AppError::new(ErrorCode::Network, e))
}

#[tauri::command]
#[specta::specta]
pub async fn spotify_sign_out(app: tauri::AppHandle) -> AppResult<()> {
    crate::spotify_account::sign_out(&app)
        .await
        .map_err(AppError::internal)
}

/// Connects the YouTube Data API with the user's own OAuth client.
#[tauri::command]
#[specta::specta]
pub async fn youtube_api_sign_in(
    app: tauri::AppHandle,
    client_id: String,
    client_secret: String,
) -> AppResult<()> {
    crate::youtube_account::sign_in(&app, client_id, client_secret)
        .await
        .map_err(|e| AppError::new(ErrorCode::Network, e))
}

#[tauri::command]
#[specta::specta]
pub async fn youtube_api_sign_out(app: tauri::AppHandle) -> AppResult<()> {
    crate::youtube_account::sign_out(&app)
        .await
        .map_err(AppError::internal)
}

/// Imports likes and library playlists now.
#[tauri::command]
#[specta::specta]
pub async fn ytm_sync_library(
    app: tauri::AppHandle,
) -> AppResult<crate::ytm_account::YtmSyncReport> {
    crate::ytm_account::sync(&app)
        .await
        .map_err(|e| AppError::new(ErrorCode::Network, e))
}
