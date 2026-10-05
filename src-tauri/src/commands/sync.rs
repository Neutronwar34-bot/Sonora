//! Sync commands (docs/specs/sync.md): providers, remote playlists, jobs,
//! review and the final report.

use sonora_sync::provider::RemotePlaylist;
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::sync_jobs::{self, Candidate, ItemView, JobView, ProviderStatus};

fn net(e: String) -> AppError {
    AppError::new(ErrorCode::Network, e)
}

/// Which services can be used, and how.
#[tauri::command]
#[specta::specta]
pub async fn sync_providers(app: AppHandle) -> Vec<ProviderStatus> {
    sync_jobs::providers(&app).await
}

/// The user's playlists on a service.
#[tauri::command]
#[specta::specta]
pub async fn sync_remote_playlists(
    app: AppHandle,
    provider: String,
) -> AppResult<Vec<RemotePlaylist>> {
    sync_jobs::remote_playlists(&app, &provider)
        .await
        .map_err(net)
}

/// Starts an import (`source`: remote playlist id or link) or an export
/// (`source`: local playlist id). Returns the job id.
#[tauri::command]
#[specta::specta]
pub async fn sync_start(
    app: AppHandle,
    direction: String,
    provider: String,
    source: String,
    name: String,
    only_auto: bool,
) -> AppResult<i64> {
    sync_jobs::start(&app, &direction, &provider, &source, &name, only_auto)
        .await
        .map_err(|e| AppError::new(ErrorCode::InvalidInput, e))
}

/// Recent jobs, newest first.
#[tauri::command]
#[specta::specta]
pub async fn sync_jobs(app: AppHandle) -> AppResult<Vec<JobView>> {
    sync_jobs::jobs(&app).await.map_err(AppError::internal)
}

#[tauri::command]
#[specta::specta]
pub async fn sync_job_items(app: AppHandle, id: i64) -> AppResult<Vec<ItemView>> {
    sync_jobs::items(&app, id).await.map_err(AppError::internal)
}

/// Picks a candidate for a track under review (`None`: skip it).
#[tauri::command]
#[specta::specta]
pub async fn sync_choose(
    app: AppHandle,
    id: i64,
    position: i64,
    candidate: Option<String>,
) -> AppResult<()> {
    sync_jobs::choose(&app, id, position, candidate)
        .await
        .map_err(AppError::internal)
}

/// Manual search for one track of a job.
#[tauri::command]
#[specta::specta]
pub async fn sync_search(
    app: AppHandle,
    id: i64,
    position: i64,
    query: String,
) -> AppResult<Vec<Candidate>> {
    sync_jobs::search(&app, id, position, &query)
        .await
        .map_err(net)
}

/// Ends the review (writes what was matched) or retries a paused job.
#[tauri::command]
#[specta::specta]
pub async fn sync_resume(app: AppHandle, id: i64) -> AppResult<()> {
    sync_jobs::resume(&app, id)
        .await
        .map_err(AppError::internal)
}

#[tauri::command]
#[specta::specta]
pub async fn sync_cancel(app: AppHandle, id: i64) -> AppResult<()> {
    sync_jobs::cancel(&app, id)
        .await
        .map_err(AppError::internal)
}

/// Saves the job report as CSV where the user chooses. `None`: cancelled.
#[tauri::command]
#[specta::specta]
pub async fn sync_save_report(app: AppHandle, id: i64) -> AppResult<Option<String>> {
    let csv = sync_jobs::report_csv(&app, id)
        .await
        .map_err(AppError::internal)?;
    let dialog = app.clone();
    let target = tauri::async_runtime::spawn_blocking(move || {
        dialog
            .dialog()
            .file()
            .set_file_name(format!("sonora-sync-{id}.csv"))
            .add_filter("CSV", &["csv"])
            .blocking_save_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;
    let Some(path) = target else {
        return Ok(None);
    };
    std::fs::write(&path, csv).map_err(|e| AppError::internal(e.to_string()))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// State of the mirror with the base platform.
#[tauri::command]
#[specta::specta]
pub fn mirror_status(app: tauri::AppHandle) -> crate::mirror::MirrorChanged {
    use tauri::Manager;
    app.try_state::<std::sync::Arc<crate::mirror::Mirror>>()
        .map(|m| m.status())
        .unwrap_or_default()
}

/// Brings the base platform's likes now (the "Sync likes" button), then
/// YouTube Music's own likes when that account is connected.
#[tauri::command]
#[specta::specta]
pub async fn mirror_sync_likes(app: tauri::AppHandle) -> AppResult<()> {
    let result = crate::mirror::run_likes(&app).await;
    let _ = crate::ytm_account::sync(&app).await;
    result.map_err(|e| AppError::new(ErrorCode::Network, e))
}

/// Mirrors with the base platform now.
#[tauri::command]
#[specta::specta]
pub async fn mirror_run_now(app: tauri::AppHandle) -> AppResult<()> {
    crate::mirror::run_once(&app)
        .await
        .map_err(|e| AppError::new(ErrorCode::Network, e))
}

/// Starts importing every liked Spotify song (progress by events).
#[tauri::command]
#[specta::specta]
pub async fn mirror_import_likes(app: tauri::AppHandle) -> AppResult<()> {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = crate::mirror::import_likes(&app).await {
            tracing::warn!("likes import failed: {e}");
        }
    });
    Ok(())
}

/// Starts giving back to Spotify the liked songs a sync bug removed there
/// (progress by the likes import events). Only adds.
#[tauri::command]
#[specta::specta]
pub async fn mirror_restore_likes(app: tauri::AppHandle, probable: bool) -> AppResult<()> {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = crate::mirror::restore_likes(&app, probable).await {
            tracing::warn!("likes restore failed: {e}");
        }
    });
    Ok(())
}

/// Liked Spotify songs with no equivalent found (manual review).
#[tauri::command]
#[specta::specta]
pub async fn mirror_unmatched_likes(
    app: tauri::AppHandle,
) -> AppResult<Vec<crate::mirror::UnmatchedLike>> {
    crate::mirror::unmatched_likes(&app)
        .await
        .map_err(AppError::internal)
}

/// Searches YouTube Music for one unmatched like.
#[tauri::command]
#[specta::specta]
pub async fn mirror_search_like(
    app: tauri::AppHandle,
    id: String,
    query: String,
) -> AppResult<Vec<Candidate>> {
    crate::mirror::search_like(&app, &id, &query)
        .await
        .map_err(|e| AppError::new(ErrorCode::Network, e))
}

/// Picks the song for an unmatched like (`None`: skip it).
#[tauri::command]
#[specta::specta]
pub async fn mirror_choose_like(
    app: tauri::AppHandle,
    id: String,
    track: Option<sonora_common::Track>,
) -> AppResult<()> {
    crate::mirror::choose_like(&app, &id, track)
        .await
        .map_err(AppError::internal)
}
