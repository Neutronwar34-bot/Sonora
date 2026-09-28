//! Download commands (see `docs/specs/downloads.md`).

use std::sync::Arc;

use sonora_common::Track;
use sonora_library::downloads::{self as queue, DownloadJob, NewDownload};
use sonora_library::playlists;
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

use crate::downloads::{Downloader, download_root};
use crate::error::{AppError, AppResult};
use crate::events::{DownloadsChanged, LibraryChanged, LibraryScope};
use crate::state::AppState;

fn changed(app: &AppHandle) {
    let _ = DownloadsChanged { finished: None }.emit(app);
}

/// Queues tracks not downloaded or queued yet; returns how many were added.
pub async fn enqueue(
    app: &AppHandle,
    state: &AppState,
    downloader: &Downloader,
    items: Vec<NewDownload>,
) -> AppResult<u32> {
    let db = state.db().await?;
    // The job keeps the format chosen now, even if the setting changes later.
    let format = state
        .settings
        .lock()
        .map(|s| crate::downloads::format_key(s.downloads.format))
        .unwrap_or("m4a");
    let n = db.write(move |c| queue::enqueue(c, &items, format)).await?;
    if n > 0 {
        downloader.wake();
        changed(app);
    }
    Ok(n)
}

#[tauri::command]
#[specta::specta]
pub async fn dl_enqueue(
    app: AppHandle,
    state: State<'_, AppState>,
    downloader: State<'_, Arc<Downloader>>,
    items: Vec<NewDownload>,
) -> AppResult<u32> {
    enqueue(&app, &state, &downloader, items).await
}

#[tauri::command]
#[specta::specta]
pub async fn dl_list(state: State<'_, AppState>, limit: u32) -> AppResult<Vec<DownloadJob>> {
    let db = state.db().await?;
    Ok(
        tauri::async_runtime::spawn_blocking(move || db.read(|c| queue::list(c, limit)))
            .await
            .map_err(|e| AppError::internal(e.to_string()))??,
    )
}

/// Pauses the given jobs, or all of them with `None`.
#[tauri::command]
#[specta::specta]
pub async fn dl_pause(
    app: AppHandle,
    state: State<'_, AppState>,
    downloader: State<'_, Arc<Downloader>>,
    ids: Option<Vec<i64>>,
) -> AppResult<()> {
    let db = state.db().await?;
    let paused = db.write(move |c| queue::pause(c, ids.as_deref())).await?;
    downloader.stop(&paused);
    changed(&app);
    Ok(())
}

/// Resumes paused jobs and retries failed ones (all with `None`).
#[tauri::command]
#[specta::specta]
pub async fn dl_resume(
    app: AppHandle,
    state: State<'_, AppState>,
    downloader: State<'_, Arc<Downloader>>,
    ids: Option<Vec<i64>>,
) -> AppResult<()> {
    let db = state.db().await?;
    db.write(move |c| queue::resume(c, ids.as_deref())).await?;
    downloader.wake();
    changed(&app);
    Ok(())
}

/// Cancels unfinished jobs and deletes their partial files.
#[tauri::command]
#[specta::specta]
pub async fn dl_cancel(
    app: AppHandle,
    state: State<'_, AppState>,
    downloader: State<'_, Arc<Downloader>>,
    ids: Vec<i64>,
) -> AppResult<()> {
    let db = state.db().await?;
    let targets = ids.clone();
    db.write(move |c| queue::cancel(c, &targets)).await?;
    downloader.stop(&ids);
    for id in ids {
        downloader.discard_partial(id);
    }
    changed(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn dl_clear_finished(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let db = state.db().await?;
    db.write(|c| queue::clear_finished(c)).await?;
    changed(&app);
    Ok(())
}

/// Deletes a downloaded file and forgets it.
#[tauri::command]
#[specta::specta]
pub async fn dl_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    track_id: String,
) -> AppResult<()> {
    let db = state.db().await?;
    let path = db
        .write(move |c| queue::remove_download(c, &track_id))
        .await?;
    if let Some(p) = path {
        let _ = std::fs::remove_file(p);
    }
    changed(&app);
    let _ = LibraryChanged {
        scope: LibraryScope::Downloads,
        playlist_id: None,
    }
    .emit(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn dl_downloaded_ids(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    let db = state.db().await?;
    Ok(db.read(queue::downloaded_ids)?)
}

/// Folder where downloads are saved.
#[tauri::command]
#[specta::specta]
pub fn dl_folder(state: State<'_, AppState>) -> Option<String> {
    let settings = state.settings.lock().ok()?.clone();
    download_root(&settings).map(|p| p.to_string_lossy().into_owned())
}

/// Downloads a whole local playlist and (with `keep`) every track added later.
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_set_keep_downloaded(
    app: AppHandle,
    state: State<'_, AppState>,
    downloader: State<'_, Arc<Downloader>>,
    id: String,
    keep: bool,
) -> AppResult<u32> {
    let db = state.db().await?;
    let pid = id.clone();
    let tracks: Vec<Track> = db
        .write(move |c| {
            playlists::set_keep_downloaded(c, &pid, keep)?;
            if keep {
                playlists::all_tracks(c, &pid)
            } else {
                Ok(Vec::new())
            }
        })
        .await?;
    let _ = LibraryChanged {
        scope: LibraryScope::Playlists,
        playlist_id: Some(id.clone()),
    }
    .emit(&app);
    let collection = format!("playlist:{id}");
    let items = tracks
        .into_iter()
        .map(|track| NewDownload {
            track,
            track_no: None,
            album_artist: None,
            collection: Some(collection.clone()),
        })
        .collect();
    enqueue(&app, &state, &downloader, items).await
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct FfmpegStatus {
    /// Ready to convert (ours or the system one).
    pub available: bool,
    /// Sonora can download it on this platform.
    pub can_install: bool,
    /// Download size to show before asking.
    pub download_mb: u32,
}

/// ffmpeg (only needed for MP3 downloads).
#[tauri::command]
#[specta::specta]
pub fn dl_ffmpeg_status(downloader: State<'_, Arc<Downloader>>) -> FfmpegStatus {
    FfmpegStatus {
        available: downloader.ffmpeg.as_ref().is_some_and(|f| f.is_available()),
        can_install: sonora_downloads::ffmpeg::Ffmpeg::can_install(),
        download_mb: sonora_downloads::ffmpeg::DOWNLOAD_MB,
    }
}

/// Downloads ffmpeg (after the user confirmed the size).
#[tauri::command]
#[specta::specta]
pub async fn dl_ffmpeg_install(downloader: State<'_, Arc<Downloader>>) -> AppResult<FfmpegStatus> {
    let ffmpeg = downloader
        .ffmpeg
        .clone()
        .ok_or_else(|| AppError::internal("no app data folder"))?;
    ffmpeg
        .install()
        .await
        .map_err(|e| AppError::new(crate::error::ErrorCode::Network, e.to_string()))?;
    Ok(dl_ffmpeg_status(downloader))
}

/// Queues tracks (downloaded or imported) to complete their tags with
/// AcoustID and MusicBrainz; returns how many were queued.
#[tauri::command]
#[specta::specta]
pub fn enrich_tracks(app: AppHandle, ids: Vec<String>) -> u32 {
    match app.try_state::<Arc<crate::enrich::Enricher>>() {
        Some(enricher) => enricher.enqueue(&app, ids),
        None => 0,
    }
}

/// Progress of the metadata enrichment queue.
#[tauri::command]
#[specta::specta]
pub fn enrich_status(app: AppHandle) -> crate::enrich::EnrichChanged {
    app.try_state::<Arc<crate::enrich::Enricher>>()
        .map(|e| e.progress())
        .unwrap_or_default()
}
