//! Lyrics commands (see `docs/specs/ipc-contract.md`).

use sonora_common::Track;
use tauri::State;

use crate::error::AppResult;
use crate::lyrics::{self, LyricsView};
use crate::state::AppState;

/// Lyrics of `track` (cached, or fetched now). `None`: nobody has them.
#[tauri::command]
#[specta::specta]
pub async fn lyrics_get(state: State<'_, AppState>, track: Track) -> AppResult<Option<LyricsView>> {
    lyrics::get(&state, &track).await
}

/// Manual sync correction for a track, in ms (±5000; positive = later).
#[tauri::command]
#[specta::specta]
pub async fn lyrics_set_offset(
    state: State<'_, AppState>,
    track_id: String,
    offset_ms: i32,
) -> AppResult<()> {
    let db = state.db().await?;
    db.write(move |c| sonora_library::lyrics::set_offset(c, &track_id, i64::from(offset_ms)))
        .await?;
    Ok(())
}
