//! System-level commands for the settings screen: audio outputs, cache usage,
//! folder picking and small persistent flags (e.g. the first-run notice).

use serde::{Deserialize, Serialize};
use sonora_audio::{AudioEngine, OutputDevice};
use specta::Type;
use std::path::{Path, PathBuf};

use base64::Engine;
use tauri::{AppHandle, Manager, State};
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
    /// Downloaded songs (the whole downloads folder) and how many files.
    pub download_bytes: u64,
    pub download_files: u32,
    /// Library database (with its journal files).
    pub database_bytes: u64,
    pub log_bytes: u64,
    /// yt-dlp, ffmpeg and custom covers.
    pub other_bytes: u64,
}

/// Total size and number of files under `dir` (0 if missing).
pub fn dir_size(dir: &Path) -> (u64, u32) {
    let mut stack = vec![dir.to_path_buf()];
    let (mut bytes, mut files) = (0u64, 0u32);
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => {
                    bytes += e.metadata().map_or(0, |m| m.len());
                    files += 1;
                }
                _ => {}
            }
        }
    }
    (bytes, files)
}

/// Space used per category (Settings > Storage).
#[tauri::command]
#[specta::specta]
pub async fn cache_usage(app: AppHandle, state: State<'_, AppState>) -> AppResult<CacheUsage> {
    let audio = state.audio_cache.clone();
    let images = state.images.clone();
    let downloads = state
        .settings
        .lock()
        .ok()
        .and_then(|s| crate::downloads::download_root(&s));
    let paths = app
        .try_state::<sonora_common::paths::AppPaths>()
        .map(|p| p.inner().clone());
    tauri::async_runtime::spawn_blocking(move || {
        let (download_bytes, download_files) = downloads.as_deref().map_or((0, 0), dir_size);
        let (database_bytes, log_bytes, other_bytes) = paths.map_or((0, 0, 0), |p| {
            let db = p.database();
            let database: u64 = ["", "-wal", "-shm"]
                .iter()
                .map(|suffix| {
                    let mut name = db.as_os_str().to_owned();
                    name.push(suffix);
                    std::fs::metadata(PathBuf::from(name)).map_or(0, |m| m.len())
                })
                .sum();
            (
                database,
                dir_size(&p.logs()).0,
                dir_size(&p.data.join("bin")).0 + dir_size(&p.tools()).0 + dir_size(&p.covers()).0,
            )
        });
        CacheUsage {
            audio_bytes: audio.map_or(0, |c| c.total_size()),
            image_bytes: images.map_or(0, |c| c.total_size()),
            download_bytes,
            download_files,
            database_bytes,
            log_bytes,
            other_bytes,
        }
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))
}

/// Opens the downloads folder in the system file manager.
#[tauri::command]
#[specta::specta]
pub fn open_downloads_folder(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let dir = state
        .settings
        .lock()
        .ok()
        .and_then(|s| crate::downloads::download_root(&s))
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "no downloads folder"))?;
    std::fs::create_dir_all(&dir).map_err(|e| AppError::internal(e.to_string()))?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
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
    pick_folder_impl(app).await
}

/// Android has no folder picker: downloads go to Music/Sonora.
#[cfg(mobile)]
async fn pick_folder_impl(_app: AppHandle) -> Option<String> {
    None
}

#[cfg(desktop)]
async fn pick_folder_impl(app: AppHandle) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dir_size_counts_nested_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::write(dir.path().join("x.bin"), [0u8; 10]).unwrap();
        std::fs::write(dir.path().join("a/b/y.bin"), [0u8; 5]).unwrap();
        assert_eq!(dir_size(dir.path()), (15, 2));
        assert_eq!(dir_size(&dir.path().join("missing")), (0, 0));
    }
}

/// Saves a PNG made by the page (a Wrapped card) where the user chooses.
/// `data` is the base64 of the PNG. Returns the path, or `None` if cancelled.
#[tauri::command]
#[specta::specta]
pub async fn save_png(
    app: tauri::AppHandle,
    name: String,
    data: String,
) -> AppResult<Option<String>> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim_start_matches("data:image/png;base64,"))
        .map_err(|e| AppError::new(ErrorCode::InvalidInput, e.to_string()))?;
    if !bytes.starts_with(b"\x89PNG") {
        return Err(AppError::new(ErrorCode::InvalidInput, "not a PNG"));
    }
    let file_name: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let dialog = app.clone();
    let target = tauri::async_runtime::spawn_blocking(move || {
        dialog
            .dialog()
            .file()
            .set_file_name(format!("{}.png", file_name.trim()))
            .add_filter("PNG", &["png"])
            .blocking_save_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;
    let Some(path) = target else {
        return Ok(None);
    };
    std::fs::write(&path, bytes).map_err(|e| AppError::internal(e.to_string()))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Writes a backup ZIP (library, settings, playlists, history and custom
/// covers; never caches, music files or secrets) where the user chooses.
/// `None` if cancelled.
#[tauri::command]
#[specta::specta]
pub async fn backup_create(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<Option<sonora_library::backup::Manifest>> {
    let db = state.db().await?;
    let day = time_stamp();
    let dialog = app.clone();
    let target = tauri::async_runtime::spawn_blocking(move || {
        dialog
            .dialog()
            .file()
            .set_file_name(format!("Sonora-copia-{day}.zip"))
            .add_filter("ZIP", &["zip"])
            .blocking_save_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;
    let Some(out) = target else {
        return Ok(None);
    };
    let covers = state.covers_dir.clone();
    let version = app.package_info().version.to_string();
    let manifest = db
        .write(move |c| {
            sonora_library::backup::create(
                c,
                covers.as_deref(),
                &out,
                &version,
                sonora_common::cache::unix_now(),
            )
        })
        .await?;
    Ok(Some(manifest))
}

/// Checks a backup the user picks and stages it for the next start (the app
/// then restarts). `None` if cancelled.
#[tauri::command]
#[specta::specta]
pub async fn backup_restore(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<Option<sonora_library::backup::Manifest>> {
    let db = state.db().await?;
    let dialog = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        dialog
            .dialog()
            .file()
            .add_filter("ZIP", &["zip"])
            .blocking_pick_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))?;
    let Some(zip) = picked else {
        return Ok(None);
    };
    let db_path = db.path().to_owned();
    let covers = state.covers_dir.clone();
    let manifest = tauri::async_runtime::spawn_blocking(move || {
        sonora_library::backup::stage_restore(&zip, &db_path, covers.as_deref())
    })
    .await
    .map_err(|e| AppError::internal(e.to_string()))?
    .map_err(|e| AppError::new(ErrorCode::InvalidInput, e.to_string()))?;
    Ok(Some(manifest))
}

/// Restarts the app (after staging a restore).
#[tauri::command]
#[specta::specta]
pub fn app_restart(app: AppHandle) {
    app.restart();
}

/// "YYYY-MM-DD" in UTC, for file names.
fn time_stamp() -> String {
    let days = sonora_common::cache::unix_now().div_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}
