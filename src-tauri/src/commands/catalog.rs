use sonora_ytm::{SearchFilter, SearchPage, Suggestions};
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
