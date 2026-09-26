//! Local music folders (docs/specs/library.md, "Archivos locales"): a
//! background scan reads tags of new or changed files, forgets deleted ones,
//! and a watcher (`notify`, 2 s debounce) rescans when something changes.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use sonora_downloads::scan;
use sonora_library::local::{self, LocalFile};
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio::sync::Notify;

use crate::events::{LibraryChanged, LibraryScope};
use crate::state::AppState;

/// Changes are applied once the folder has been quiet this long.
const DEBOUNCE: Duration = Duration::from_secs(2);
/// Files written to the database per transaction.
const BATCH: usize = 200;

#[derive(Debug, Clone, Default, Serialize, Type)]
pub struct ScanReport {
    /// Audio files found in the folders.
    pub files: u32,
    /// New or changed files read.
    pub updated: u32,
    /// Files that disappeared.
    pub removed: u32,
    /// Files whose tags couldn't be read.
    pub failed: u32,
}

pub struct LocalLibrary {
    app: AppHandle,
    wake: Notify,
    scanning: AtomicBool,
    watcher: Mutex<Option<RecommendedWatcher>>,
    last: Mutex<Option<ScanReport>>,
}

impl LocalLibrary {
    pub fn new(app: AppHandle) -> Arc<Self> {
        Arc::new(Self {
            app,
            wake: Notify::new(),
            scanning: AtomicBool::new(false),
            watcher: Mutex::default(),
            last: Mutex::default(),
        })
    }

    fn folders(&self) -> Vec<PathBuf> {
        self.app
            .state::<AppState>()
            .settings
            .lock()
            .map(|s| s.library.local_folders.iter().map(PathBuf::from).collect())
            .unwrap_or_default()
    }

    /// Scans at startup, then whenever the watcher or the settings ask.
    pub fn start(self: &Arc<Self>) {
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                this.rewatch();
                if let Err(e) = this.scan().await {
                    tracing::warn!("local scan failed: {e}");
                }
                this.wake.notified().await;
                // Let a burst of file events settle.
                loop {
                    tokio::select! {
                        () = this.wake.notified() => {}
                        () = tokio::time::sleep(DEBOUNCE) => break,
                    }
                }
            }
        });
    }

    /// Asks for a rescan (folders changed in settings, or a manual rescan).
    pub fn request_scan(&self) {
        self.wake.notify_one();
    }

    pub fn last_report(&self) -> Option<ScanReport> {
        self.last.lock().ok().and_then(|l| l.clone())
    }

    pub fn is_scanning(&self) -> bool {
        self.scanning.load(Ordering::Relaxed)
    }

    /// Watches the configured folders (replacing the previous watcher).
    fn rewatch(self: &Arc<Self>) {
        let folders = self.folders();
        let weak = Arc::downgrade(self);
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let Ok(ev) = res else { return };
            let relevant = ev
                .paths
                .iter()
                .any(|p| scan::is_audio(p) || p.extension().is_none());
            if relevant
                && !ev.kind.is_access()
                && let Some(this) = weak.upgrade()
            {
                this.wake.notify_one();
            }
        });
        let mut watcher = match watcher {
            Ok(w) => w,
            Err(e) => {
                tracing::warn!("cannot watch music folders: {e}");
                return;
            }
        };
        for f in &folders {
            if let Err(e) = watcher.watch(f, RecursiveMode::Recursive) {
                tracing::warn!(folder = %f.display(), "cannot watch folder: {e}");
            }
        }
        if let Ok(mut w) = self.watcher.lock() {
            *w = Some(watcher);
        }
    }

    async fn scan(&self) -> Result<ScanReport, String> {
        if self.scanning.swap(true, Ordering::AcqRel) {
            return Ok(ScanReport::default());
        }
        let result = self.scan_inner().await;
        self.scanning.store(false, Ordering::Release);
        if let Ok(r) = &result {
            tracing::info!(
                files = r.files,
                updated = r.updated,
                removed = r.removed,
                failed = r.failed,
                "local files scanned"
            );
            if let Ok(mut l) = self.last.lock() {
                *l = Some(r.clone());
            }
            if r.updated > 0 || r.removed > 0 {
                let ev = LibraryChanged {
                    scope: LibraryScope::Local,
                    playlist_id: None,
                };
                if let Err(e) = ev.emit(&self.app) {
                    tracing::debug!("cannot emit local change: {e}");
                }
            }
        }
        result
    }

    async fn scan_inner(&self) -> Result<ScanReport, String> {
        let state = self.app.state::<AppState>();
        let db = state.db().await.map_err(|e| e.message)?;
        let covers = state.covers_dir.clone();
        let folders = self.folders();
        let (known, downloads) = {
            let db = db.clone();
            tauri::async_runtime::spawn_blocking(move || {
                db.read(|c| Ok((local::known_files(c)?, local::download_paths(c)?)))
            })
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?
        };
        let found: Vec<(PathBuf, i64)> = tauri::async_runtime::spawn_blocking(move || {
            folders.iter().flat_map(|f| scan::walk(f)).collect()
        })
        .await
        .map_err(|e| e.to_string())?;

        let mut report = ScanReport {
            files: found.len() as u32,
            ..ScanReport::default()
        };
        let mut present = HashSet::new();
        let mut todo = Vec::new();
        for (path, mtime) in found {
            let key = path.to_string_lossy().into_owned();
            if downloads.contains(&key) {
                continue;
            }
            if known.get(&key) != Some(&mtime) {
                todo.push((path, mtime));
            }
            present.insert(key);
        }
        for chunk in todo.chunks(BATCH) {
            let chunk = chunk.to_vec();
            let covers = covers.clone();
            let (files, failed) =
                tauri::async_runtime::spawn_blocking(move || read_files(&chunk, covers.as_deref()))
                    .await
                    .map_err(|e| e.to_string())?;
            report.updated += files.len() as u32;
            report.failed += failed;
            db.write(move |c| local::upsert_local(c, &files))
                .await
                .map_err(|e| e.to_string())?;
        }
        report.removed = db
            .write(move |c| local::remove_missing(c, &present))
            .await
            .map_err(|e| e.to_string())? as u32;
        Ok(report)
    }
}

/// Reads tags (and saves each album's cover once). Returns the files and how
/// many couldn't be read.
fn read_files(paths: &[(PathBuf, i64)], covers: Option<&Path>) -> (Vec<LocalFile>, u32) {
    let mut out = Vec::with_capacity(paths.len());
    let mut failed = 0;
    for (path, mtime) in paths {
        let tags = match scan::read_tags(path) {
            Ok(t) => t,
            Err(e) => {
                tracing::debug!(file = %path.display(), "unreadable tags: {e}");
                failed += 1;
                continue;
            }
        };
        let cover = match (&tags.picture, covers) {
            (Some(bytes), Some(dir)) => {
                let key = local::album_key(
                    tags.album.as_deref().unwrap_or(&tags.title),
                    tags.album_artist
                        .as_deref()
                        .or(tags.artists.first().map(String::as_str)),
                );
                save_cover(dir, &key, bytes)
            }
            _ => None,
        };
        out.push(LocalFile {
            path: path.to_string_lossy().into_owned(),
            mtime: *mtime,
            title: tags.title,
            artists: tags.artists,
            album: tags.album,
            album_artist: tags.album_artist,
            year: tags.year,
            duration_ms: tags.duration_ms,
            cover,
        });
    }
    (out, failed)
}

/// `local-<key>.<ext>` in the covers directory (written once per album).
fn save_cover(dir: &Path, key: &str, bytes: &[u8]) -> Option<String> {
    let ext = match bytes {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xFF, 0xD8, 0xFF, ..] => "jpg",
        _ => return None,
    };
    let name = format!("local-{key}.{ext}");
    let path = dir.join(&name);
    if !path.exists()
        && let Err(e) = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, bytes))
    {
        tracing::debug!("cannot save local cover: {e}");
        return None;
    }
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_are_saved_once_per_album() {
        let dir = tempfile::tempdir().unwrap();
        let jpg = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
        assert_eq!(
            save_cover(dir.path(), "abc", &jpg).as_deref(),
            Some("local-abc.jpg")
        );
        // The second call keeps the existing file.
        assert_eq!(
            save_cover(dir.path(), "abc", &[0xFF, 0xD8, 0xFF, 9]).as_deref(),
            Some("local-abc.jpg")
        );
        assert_eq!(
            std::fs::read(dir.path().join("local-abc.jpg")).unwrap(),
            jpg
        );
        assert_eq!(save_cover(dir.path(), "x", b"GIF89a"), None);
    }
}
