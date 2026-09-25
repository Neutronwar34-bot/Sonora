//! Library commands (see `docs/specs/library.md`).

use sonora_common::Track;
use tauri::State;

use crate::error::AppResult;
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
    .map_err(|e| crate::error::AppError::internal(e.to_string()))??)
}
