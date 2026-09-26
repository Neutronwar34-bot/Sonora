//! System-level commands for the settings screen: audio outputs, cache usage,
//! folder picking and small persistent flags (e.g. the first-run notice).

use serde::{Deserialize, Serialize};
use sonora_audio::{AudioEngine, OutputDevice};
use specta::Type;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::state::AppState;

/// Output devices; the one marked default is what "system default" uses now.
#[tauri::command]
#[specta::specta]
pub async fn audio_output_devices() -> AppResult<Vec<OutputDevice>> {
    // Enumerating can take a while with some drivers: keep it off the IPC thread.
    tauri::async_runtime::spawn_blocking(AudioEngine::output_devices)
        .await
        .map_err(|e| AppError::internal(e.to_string()))
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct CacheUsage {
    pub audio_bytes: u64,
    pub image_bytes: u64,
}

#[tauri::command]
#[specta::specta]
pub async fn cache_usage(state: State<'_, AppState>) -> AppResult<CacheUsage> {
    let audio = state.audio_cache.clone();
    let images = state.images.clone();
    tauri::async_runtime::spawn_blocking(move || CacheUsage {
        audio_bytes: audio.map_or(0, |c| c.total_size()),
        image_bytes: images.map_or(0, |c| c.total_size()),
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CacheKind {
    Audio,
    Images,
}

/// Empties a cache (the track playing now is kept).
#[tauri::command]
#[specta::specta]
pub async fn cache_clear(state: State<'_, AppState>, kind: CacheKind) -> AppResult<()> {
    let audio = state.audio_cache.clone();
    let images = state.images.clone();
    tauri::async_runtime::spawn_blocking(move || match kind {
        CacheKind::Audio => audio.map_or(Ok(()), |c| c.clear()),
        CacheKind::Images => images.map_or(Ok(()), |c| c.clear()),
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))?
    .map_err(|e| AppError::internal(e.to_string()))
}

/// Opens the system folder picker; `None` if cancelled.
#[tauri::command]
#[specta::specta]
pub async fn pick_folder(app: AppHandle) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .ok()
    .flatten()
}

fn flag_key(key: &str) -> AppResult<String> {
    if key.is_empty()
        || key.len() > 64
        || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(AppError::new(ErrorCode::InvalidInput, "invalid flag name"));
    }
    Ok(format!("flag:{key}"))
}

/// Small persistent UI flags (stored in `app_state`).
#[tauri::command]
#[specta::specta]
pub async fn app_flag_get(state: State<'_, AppState>, key: String) -> AppResult<Option<String>> {
    let key = flag_key(&key)?;
    let db = state.db().await?;
    Ok(db.read(|c| sonora_library::app_state::get(c, &key))?)
}

#[tauri::command]
#[specta::specta]
pub async fn app_flag_set(state: State<'_, AppState>, key: String, value: String) -> AppResult<()> {
    let key = flag_key(&key)?;
    let db = state.db().await?;
    Ok(db
        .write(move |c| sonora_library::app_state::set(c, &key, &value))
        .await?)
}
