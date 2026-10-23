//! YouTube on the TV (see `crate::tv`).

use tauri::AppHandle;

use crate::error::AppResult;
use crate::tv::{self, TvScreen};

/// Paired TVs.
#[tauri::command]
#[specta::specta]
pub async fn tv_screens(app: AppHandle) -> AppResult<Vec<TvScreen>> {
    tv::screens(&app).await
}

/// Pairs with the code shown by the TV's YouTube app ("Link with TV code").
#[tauri::command]
#[specta::specta]
pub async fn tv_pair(app: AppHandle, code: String) -> AppResult<TvScreen> {
    tv::pair(&app, &code).await
}

/// Forgets a paired TV.
#[tauri::command]
#[specta::specta]
pub async fn tv_forget(app: AppHandle, id: String) -> AppResult<()> {
    tv::forget(&app, &id).await
}

/// Plays these songs on the TV, from `index` at `at_ms`.
#[tauri::command]
#[specta::specta]
pub async fn tv_play(
    app: AppHandle,
    id: String,
    video_ids: Vec<String>,
    index: u32,
    at_ms: u32,
) -> AppResult<()> {
    tv::play(&app, &id, &video_ids, index as usize, u64::from(at_ms)).await
}

/// `play`, `pause`, `next`, `previous` or `stop` on the TV.
#[tauri::command]
#[specta::specta]
pub async fn tv_control(app: AppHandle, id: String, action: String) -> AppResult<()> {
    tv::control(&app, &id, &action).await
}
