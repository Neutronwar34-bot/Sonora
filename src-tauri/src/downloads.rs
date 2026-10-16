//! Download orchestrator (see `docs/specs/downloads.md`): claims jobs from the
//! persistent queue up to the configured concurrency, downloads each one
//! (from the audio cache when complete, else by ranges with resume), tags it
//! and moves it into the library folder. Progress is batched every 500 ms.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sonora_common::paths::AppPaths;
use sonora_common::settings::{DownloadFormat, Settings};
use sonora_common::stream::Codec;
use sonora_downloads::paths::{Placement, destination, unique};
use sonora_downloads::tag::{TagInfo, write_lyrics, write_tags};
use sonora_downloads::{Error as DlError, fetch};
use sonora_library::Database;
use sonora_library::downloads::{self as queue, DownloadJob};
use sonora_resolver::AudioPrefs;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio::sync::Notify;

use crate::events::{
    DownloadProgress, DownloadsChanged, DownloadsProgress, LibraryChanged, LibraryScope,
};
use crate::state::AppState;

const PROGRESS_EVERY: Duration = Duration::from_millis(500);
/// Progress is written to the database every this many progress ticks.
const PERSIST_EVERY_TICKS: u32 = 4;
const MAX_ATTEMPTS: u32 = 3;
const PARTIAL_DIR: &str = ".sonora-partial";

pub struct Downloader {
    app: AppHandle,
    http: reqwest::Client,
    /// Running jobs and their cancel flags.
    active: Mutex<HashMap<i64, Arc<AtomicBool>>>,
    progress: Mutex<HashMap<i64, (u64, Option<u64>)>>,
    dirty: AtomicBool,
    wake: Notify,
    /// ffmpeg for MP3 (downloaded on demand).
    pub ffmpeg: Option<Arc<sonora_downloads::ffmpeg::Ffmpeg>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Destination root from settings (or the platform default).
pub fn download_root(settings: &Settings) -> Option<PathBuf> {
    settings
        .downloads
        .folder
        .as_deref()
        .filter(|f| !f.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| AppPaths::default_downloads().ok())
}

/// Download format as stored in the job (`downloads.format`).
pub fn format_key(f: DownloadFormat) -> &'static str {
    match f {
        DownloadFormat::M4a => "m4a",
        DownloadFormat::Opus => "opus",
        DownloadFormat::Mp3 => "mp3",
    }
}

fn format_from_key(key: &str) -> DownloadFormat {
    match key {
        "opus" => DownloadFormat::Opus,
        "mp3" => DownloadFormat::Mp3,
        _ => DownloadFormat::M4a,
    }
}

fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Renames fail across volumes: copy and delete instead.
    std::fs::rename(from, to).or_else(|_| {
        std::fs::copy(from, to)?;
        std::fs::remove_file(from)
    })
}

impl Downloader {
    pub fn new(app: AppHandle) -> Arc<Self> {
        // Longer timeouts than the shared client: a 10 MB range can take a while.
        let http = sonora_common::http::with_roots(reqwest::Client::builder())
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_default();
        let ffmpeg = app.try_state::<AppPaths>().map(|p| {
            Arc::new(sonora_downloads::ffmpeg::Ffmpeg::new(
                &p.data.join("bin"),
                http.clone(),
            ))
        });
        Arc::new(Self {
            app,
            http,
            active: Mutex::default(),
            progress: Mutex::default(),
            dirty: AtomicBool::new(false),
            wake: Notify::new(),
            ffmpeg,
        })
    }

    fn state(&self) -> tauri::State<'_, AppState> {
        self.app.state::<AppState>()
    }

    fn settings(&self) -> Settings {
        lock(&self.state().settings).clone()
    }

    /// Starts the scheduler and the progress emitter.
    pub fn start(self: &Arc<Self>) {
        let this = self.clone();
        tauri::async_runtime::spawn(async move { this.schedule().await });
        let this = self.clone();
        tauri::async_runtime::spawn(async move { this.emit_progress().await });
    }

    /// Re-checks the queue now (after enqueue/resume or a finished job).
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// Stops running jobs (their rows were already paused or deleted).
    pub fn stop(&self, ids: &[i64]) {
        let active = lock(&self.active);
        for id in ids {
            if let Some(flag) = active.get(id) {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Deletes the partial file of a cancelled job.
    pub fn discard_partial(&self, id: i64) {
        if let Some(root) = download_root(&self.settings()) {
            let dir = root.join(PARTIAL_DIR);
            for ext in ["m4a", "webm", "opus", "mp3"] {
                let _ = std::fs::remove_file(dir.join(format!("{id}.{ext}.part")));
                let _ = std::fs::remove_file(dir.join(format!("{id}.{ext}")));
            }
        }
    }

    fn changed(&self, finished: Option<String>) {
        let has_file = finished.is_some();
        if let Err(e) = (DownloadsChanged { finished }).emit(&self.app) {
            tracing::warn!("cannot emit downloads-changed: {e}");
        }
        if has_file {
            // "Downloaded only" filters and badges live in library views.
            let _ = LibraryChanged {
                scope: LibraryScope::Downloads,
                playlist_id: None,
            }
            .emit(&self.app);
        }
    }

    async fn schedule(self: Arc<Self>) {
        let Ok(db) = self.state().db().await else {
            return;
        };
        // Files downloaded or imported before loudness existed: measure them slowly.
        let sweep_db = db.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let Ok(files) = sweep_db.read(|c| sonora_library::tracks::unmeasured_files(c, 500))
            else {
                return;
            };
            for (id, path) in files {
                if let Ok(lufs) = sonora_audio::loudness::measure_file(std::path::Path::new(&path))
                {
                    sweep_db.write_detached(move |c| {
                        sonora_library::tracks::set_loudness(c, &id, lufs)
                    });
                }
            }
        });
        match db.write(|c| queue::reset_running(c)).await {
            Ok(n) if n > 0 => tracing::info!(n, "resuming interrupted downloads"),
            Ok(_) => {}
            Err(e) => tracing::warn!("cannot reset downloads: {e}"),
        }
        loop {
            let settings = self.settings();
            let limit = usize::from(settings.downloads.concurrent.clamp(1, 6));
            let free = limit.saturating_sub(lock(&self.active).len());
            if free > 0 && !settings.storage.offline_mode {
                match db.write(move |c| queue::claim(c, free as u32)).await {
                    Ok(jobs) if !jobs.is_empty() => {
                        for job in jobs {
                            self.spawn_job(db.clone(), job);
                        }
                        self.changed(None);
                    }
                    Ok(_) => {}
                    Err(e) => tracing::warn!("cannot claim downloads: {e}"),
                }
            }
            tokio::select! {
                () = self.wake.notified() => {}
                () = tokio::time::sleep(Duration::from_secs(5)) => {}
            }
        }
    }

    /// Lyrics for a finished download, as the settings say: embedded as
    /// plain text and/or saved as `.lrc` next to the file (synced only).
    async fn attach_lyrics(&self, track: &sonora_common::Track, file: &Path) {
        let s = self.settings().downloads;
        if !s.embed_lyrics && !s.save_lrc {
            return;
        }
        let lyrics = match crate::lyrics::get(&self.app.state::<AppState>(), track).await {
            Ok(Some(l)) if !l.lines.is_empty() => l,
            Ok(_) => return,
            Err(e) => {
                tracing::debug!(track = track.video_id, "no lyrics for download: {e}");
                return;
            }
        };
        if s.save_lrc
            && let Some(lrc) = lyrics.to_lrc()
            && let Err(e) = std::fs::write(file.with_extension("lrc"), lrc)
        {
            tracing::warn!(track = track.video_id, "cannot save .lrc: {e}");
        }
        if s.embed_lyrics {
            let (file, text) = (file.to_owned(), lyrics.plain_text());
            let written =
                tauri::async_runtime::spawn_blocking(move || write_lyrics(&file, &text)).await;
            if let Ok(Err(e)) = written {
                tracing::warn!(track = track.video_id, "cannot embed lyrics: {e}");
            }
        }
    }

    fn spawn_job(self: &Arc<Self>, db: Arc<Database>, job: DownloadJob) {
        let cancel = Arc::new(AtomicBool::new(false));
        lock(&self.active).insert(job.id, cancel.clone());
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            let id = job.id;
            let track_id = job.track.video_id.clone();
            let mut result = this.process(&job, &cancel).await;
            // A folder that vanished mid-way (the partial folder cleared, a
            // drive reconnected): every job failed at once with "file not
            // found". The folders are made again and the job tried once more.
            if let Err(DlError::Io(e)) = &result
                && e.kind() == std::io::ErrorKind::NotFound
                && !cancel.load(std::sync::atomic::Ordering::Relaxed)
            {
                tracing::info!(id, track = %track_id, "download retried after a missing file: {e}");
                result = this.process(&job, &cancel).await;
            }
            lock(&this.active).remove(&id);
            lock(&this.progress).remove(&id);
            let finished = match result {
                Ok(path) => {
                    let file = path.clone();
                    let path = path.to_string_lossy().into_owned();
                    let tid = track_id.clone();
                    if let Err(e) = db.write(move |c| queue::complete(c, id, &tid, &path)).await {
                        tracing::warn!(id, "cannot record finished download: {e}");
                    }
                    let lyrics_for = this.clone();
                    let (track, lyrics_file) = (job.track.clone(), file.clone());
                    tauri::async_runtime::spawn(async move {
                        lyrics_for.attach_lyrics(&track, &lyrics_file).await;
                    });
                    // EBU R128 loudness for normalization, in the background.
                    let (db2, tid) = (db.clone(), track_id.clone());
                    tauri::async_runtime::spawn_blocking(move || {
                        match sonora_audio::loudness::measure_file(&file) {
                            Ok(lufs) => db2.write_detached(move |c| {
                                sonora_library::tracks::set_loudness(c, &tid, lufs)
                            }),
                            Err(e) => tracing::debug!(track = tid, "loudness not measured: {e}"),
                        }
                    });
                    Some(track_id)
                }
                // Paused or cancelled: the row already says so (requeue covers shutdown races).
                Err(DlError::Cancelled) => {
                    let _ = db.write(move |c| queue::requeue(c, id)).await;
                    None
                }
                Err(e) => {
                    tracing::warn!(id, track = %track_id, "download failed: {e}");
                    let msg = e.to_string();
                    let _ = db.write(move |c| queue::fail(c, id, &msg)).await;
                    None
                }
            };
            this.changed(finished);
            this.wake();
        });
    }

    fn report(self: &Arc<Self>, id: i64) -> impl FnMut(u64, Option<u64>) + Send + use<> {
        let this = self.clone();
        move |done, total| {
            lock(&this.progress).insert(id, (done, total));
            this.dirty.store(true, Ordering::Relaxed);
        }
    }

    async fn process(
        self: &Arc<Self>,
        job: &DownloadJob,
        cancel: &AtomicBool,
    ) -> Result<PathBuf, DlError> {
        let settings = self.settings();
        let root = download_root(&settings)
            .ok_or_else(|| DlError::Io(std::io::Error::other("no download folder")))?;
        let partial = root.join(PARTIAL_DIR);
        std::fs::create_dir_all(&partial)?;
        let format = format_from_key(&job.format);
        // M4A keeps AAC as is; Opus wants the WebM/Opus stream; MP3 takes
        // whatever is best and transcodes it.
        let prefs = AudioPrefs {
            prefer_opus: format != DownloadFormat::M4a,
            low_bitrate: false,
        };
        let id = &job.track.video_id;
        let state = self.state();
        let mut report = self.report(job.id);
        if format == DownloadFormat::Mp3 && !self.ffmpeg.as_ref().is_some_and(|f| f.is_available())
        {
            return Err(DlError::Io(std::io::Error::other(
                "ffmpeg is needed for MP3: install it in Settings > Downloads",
            )));
        }

        // 1. Complete in the audio cache in a usable container? Copy it.
        let wanted_ext = |e: &str| match format {
            DownloadFormat::M4a => e == "m4a",
            DownloadFormat::Opus => e == "webm",
            DownloadFormat::Mp3 => true,
        };
        let cached = state
            .audio_cache
            .as_ref()
            .and_then(|c| c.complete_path(id))
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(wanted_ext)
            });
        let mut source_ext = cached.as_ref().and_then(|p| p.extension()).map_or_else(
            || {
                if prefs.prefer_opus {
                    "webm".to_owned()
                } else {
                    "m4a".to_owned()
                }
            },
            |e| e.to_string_lossy().into_owned(),
        );
        let mut part = partial.join(format!("{}.{source_ext}.part", job.id));
        if let Some(src) = cached {
            std::fs::copy(&src, &part)?;
            let len = std::fs::metadata(&part)?.len();
            report(len, Some(len));
        } else {
            // 2. Resolve and download by ranges; expired URLs are re-resolved.
            let resolver = state
                .resolver
                .clone()
                .ok_or_else(|| DlError::Io(std::io::Error::other("resolver unavailable")))?;
            let mut attempt = 0;
            loop {
                attempt += 1;
                let stream = resolver
                    .resolve(id, &prefs)
                    .await
                    .map_err(|e| DlError::Io(std::io::Error::other(e.to_string())))?;
                let ext = if stream.codec == Codec::Aac {
                    "m4a"
                } else {
                    "webm"
                };
                if format == DownloadFormat::M4a && ext != "m4a" {
                    return Err(DlError::Io(std::io::Error::other(
                        "no AAC stream for this track (try Opus)",
                    )));
                }
                if ext != source_ext {
                    source_ext = ext.to_owned();
                    part = partial.join(format!("{}.{source_ext}.part", job.id));
                }
                match fetch::download(&self.http, &stream, &part, cancel, &mut report).await {
                    Ok(_) => break,
                    Err(e) if e.is_transient() && attempt < MAX_ATTEMPTS => {
                        tracing::debug!(id, attempt, "download retry: {e}");
                        resolver.invalidate(id);
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(DlError::Cancelled);
        }

        // 2b. Convert: Opus is remuxed natively, MP3 goes through ffmpeg. An
        // Opus request that only found AAC keeps the M4A.
        let (part, final_ext) = match (format, source_ext.as_str()) {
            (DownloadFormat::Opus, "webm") => {
                let out = partial.join(format!("{}.opus", job.id));
                let (src, dst) = (part.clone(), out.clone());
                tauri::async_runtime::spawn_blocking(move || {
                    sonora_audio::remux::webm_to_ogg_opus(&src, &dst)
                })
                .await
                .map_err(|e| DlError::Io(std::io::Error::other(e.to_string())))?
                .map_err(|e| DlError::Io(std::io::Error::other(e.to_string())))?;
                let _ = std::fs::remove_file(&part);
                (out, "opus")
            }
            (DownloadFormat::Mp3, _) => {
                let out = partial.join(format!("{}.mp3", job.id));
                let ffmpeg = self
                    .ffmpeg
                    .clone()
                    .ok_or_else(|| DlError::Io(std::io::Error::other("ffmpeg unavailable")))?;
                // ffmpeg picks the demuxer from the extension.
                let named = partial.join(format!("{}.{source_ext}", job.id));
                std::fs::rename(&part, &named)?;
                let result = ffmpeg.to_mp3(&named, &out).await;
                let _ = std::fs::remove_file(&named);
                result?;
                (out, "mp3")
            }
            _ => (part, "m4a"),
        };

        // 3. Tags and cover (a tagging failure keeps the untagged file).
        let track = &job.track;
        let cover = match (&track.thumbnail, &state.images) {
            (Some(t), Some(images)) if settings.downloads.embed_cover => {
                images.get(&t.url, 1024).await.ok().map(|(bytes, _)| bytes)
            }
            _ => None,
        };
        let info = TagInfo {
            title: track.title.clone(),
            artists: track.artists.iter().map(|a| a.name.clone()).collect(),
            album_artist: job.album_artist.clone(),
            album: track.album.as_ref().map(|a| a.title.clone()),
            track_no: job.track_no,
            year: track.year,
            cover,
        };
        let tag_path = part.clone();
        match tauri::async_runtime::spawn_blocking(move || write_tags(&tag_path, &info)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!(id, "cannot tag download: {e}"),
            Err(e) => tracing::warn!(id, "tagging task failed: {e}"),
        }

        // 4. Move into place.
        let artist = job
            .album_artist
            .clone()
            .or_else(|| track.artists.first().map(|a| a.name.clone()))
            .unwrap_or_default();
        let album = track.album.as_ref().map(|a| a.title.as_str());
        let dest = unique(destination(
            &root,
            &Placement {
                title: &track.title,
                artist: &artist,
                album,
                track_no: job.track_no,
                ext: final_ext,
            },
        ));
        move_file(&part, &dest)?;
        Ok(dest)
    }

    async fn emit_progress(self: Arc<Self>) {
        let mut ticks = 0u32;
        loop {
            tokio::time::sleep(PROGRESS_EVERY).await;
            if !self.dirty.swap(false, Ordering::Relaxed) {
                continue;
            }
            let items: Vec<DownloadProgress> = lock(&self.progress)
                .iter()
                .map(|(&id, &(bytes_done, bytes_total))| DownloadProgress {
                    id,
                    bytes_done,
                    bytes_total,
                })
                .collect();
            ticks += 1;
            if ticks.is_multiple_of(PERSIST_EVERY_TICKS)
                && let Ok(db) = self.state().db().await
            {
                let rows = items.clone();
                db.write_detached(move |c| {
                    for p in &rows {
                        queue::set_progress(c, p.id, p.bytes_done, p.bytes_total)?;
                    }
                    Ok(())
                });
            }
            if let Err(e) = (DownloadsProgress { items }).emit(&self.app) {
                tracing::debug!("cannot emit download progress: {e}");
            }
        }
    }
}
