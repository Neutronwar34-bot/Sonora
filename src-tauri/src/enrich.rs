//! Metadata enrichment queue: fingerprint each downloaded or imported file,
//! look it up in AcoustID and MusicBrainz, then write the tags into the file
//! and the ISRC and year into the library. One track at a time.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use sonora_downloads::tag::{ExtraTags, write_extra_tags};
use sonora_integrations::metadata::{Enrichment, Known, MetadataClient, MetadataError};
use sonora_library::tracks;
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio::sync::mpsc;

use crate::state::AppState;

/// Progress of the enrichment queue.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct EnrichChanged {
    pub running: bool,
    /// Tracks queued since the queue was last idle.
    pub total: u32,
    pub done: u32,
    /// Tags completed.
    pub found: u32,
    /// No trustworthy match (or not an audio file on disk).
    pub not_found: u32,
    pub failed: u32,
    /// Why the queue stopped early: `no_key` or `invalid_key`.
    pub stopped: Option<String>,
}

enum Outcome {
    Found,
    NotFound,
}

pub struct Enricher {
    tx: mpsc::UnboundedSender<String>,
    progress: Mutex<EnrichChanged>,
}

impl Enricher {
    pub fn progress(&self) -> EnrichChanged {
        self.progress
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Queues tracks; returns how many were added.
    pub fn enqueue(&self, app: &AppHandle, ids: Vec<String>) -> u32 {
        let mut added = 0;
        {
            let mut p = self.progress.lock().unwrap_or_else(|p| p.into_inner());
            if !p.running {
                *p = EnrichChanged {
                    running: true,
                    ..EnrichChanged::default()
                };
            }
            for id in ids {
                if self.tx.send(id).is_ok() {
                    added += 1;
                }
            }
            p.total += added;
        }
        self.emit(app);
        added
    }

    fn update(&self, app: &AppHandle, f: impl FnOnce(&mut EnrichChanged)) {
        {
            let mut p = self.progress.lock().unwrap_or_else(|p| p.into_inner());
            f(&mut p);
        }
        self.emit(app);
    }

    fn emit(&self, app: &AppHandle) {
        if let Err(e) = self.progress().emit(app) {
            tracing::debug!("cannot emit enrich progress: {e}");
        }
    }
}

fn acoustid_key(app: &AppHandle) -> Option<String> {
    let state = app.try_state::<AppState>()?;
    let settings = state.settings.lock().ok()?;
    let key = settings.accounts.acoustid_key.trim();
    (!key.is_empty()).then(|| key.to_owned())
}

async fn enrich_one(
    app: &AppHandle,
    client: &MetadataClient,
    key: &str,
    id: &str,
) -> Result<Outcome, MetadataError> {
    let other = |e: String| MetadataError::Service(e);
    let db = app
        .state::<AppState>()
        .db()
        .await
        .map_err(|e| other(e.to_string()))?;
    let (track, path) = {
        let id = id.to_owned();
        db.read(move |c| Ok((tracks::get(c, &id)?, tracks::local_file(c, &id)?)))
            .map_err(|e| other(e.to_string()))?
    };
    let (Some(track), Some(path)) = (track, path) else {
        return Ok(Outcome::NotFound);
    };
    let file = std::path::PathBuf::from(&path);
    if !file.is_file() {
        return Ok(Outcome::NotFound);
    }
    let print = {
        let file = file.clone();
        tauri::async_runtime::spawn_blocking(move || {
            sonora_audio::fingerprint::fingerprint_file(&file)
        })
        .await
        .map_err(|e| other(e.to_string()))?
    };
    let print = match print {
        Ok(p) => p,
        Err(e) => {
            tracing::debug!(%path, "cannot fingerprint: {e}");
            return Ok(Outcome::NotFound);
        }
    };
    let known = Known {
        title: track.title.clone(),
        album: track.album.as_ref().map(|a| a.title.clone()),
    };
    let Some(mut found) = client
        .acoustid(key, &print.fingerprint, print.duration_secs, &known)
        .await?
    else {
        return Ok(Outcome::NotFound);
    };
    // MusicBrainz only adds detail: keep the AcoustID match if it fails.
    if let Err(e) = client.complete(&mut found, &known).await {
        tracing::debug!("MusicBrainz lookup failed: {e}");
    }
    write(&db, id, &file, &found).await?;
    Ok(Outcome::Found)
}

async fn write(
    db: &sonora_library::Database,
    id: &str,
    file: &std::path::Path,
    e: &Enrichment,
) -> Result<(), MetadataError> {
    let extra = ExtraTags {
        isrc: e.isrc.clone(),
        track_no: e.track_no,
        disc_no: e.disc_no,
        date: e.date.clone(),
        label: e.label.clone(),
        recording_id: Some(e.recording_id.clone()),
        release_id: e.release_id.clone(),
    };
    let target = file.to_owned();
    tauri::async_runtime::spawn_blocking(move || write_extra_tags(&target, &extra))
        .await
        .map_err(|e| MetadataError::Service(e.to_string()))?
        .map_err(|e| MetadataError::Service(format!("tags: {e}")))?;
    let (id, isrc, year) = (id.to_owned(), e.isrc.clone(), e.year());
    db.write(move |c| tracks::set_identifiers(c, &id, isrc.as_deref(), year))
        .await
        .map_err(|e| MetadataError::Service(e.to_string()))
}

async fn run(app: AppHandle, enricher: Arc<Enricher>, mut rx: mpsc::UnboundedReceiver<String>) {
    let client = match MetadataClient::new() {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("metadata client unavailable: {e}");
            return;
        }
    };
    while let Some(id) = rx.recv().await {
        let stop = |reason: &str, rx: &mut mpsc::UnboundedReceiver<String>| {
            // Drop the rest of the queue: every item would fail the same way.
            while rx.try_recv().is_ok() {}
            let reason = reason.to_owned();
            enricher.update(&app, |p| {
                p.running = false;
                p.stopped = Some(reason);
            });
        };
        let Some(key) = acoustid_key(&app) else {
            stop("no_key", &mut rx);
            continue;
        };
        let outcome = enrich_one(&app, &client, &key, &id).await;
        if matches!(outcome, Err(MetadataError::InvalidKey(_))) {
            stop("invalid_key", &mut rx);
            continue;
        }
        enricher.update(&app, |p| {
            p.done += 1;
            match &outcome {
                Ok(Outcome::Found) => p.found += 1,
                Ok(Outcome::NotFound) => p.not_found += 1,
                Err(e) => {
                    tracing::debug!(%id, "enrichment failed: {e}");
                    p.failed += 1;
                }
            }
            if p.done >= p.total {
                p.running = false;
            }
        });
    }
}

/// Starts the queue worker.
pub fn start(app: &AppHandle) {
    let (tx, rx) = mpsc::unbounded_channel();
    let enricher = Arc::new(Enricher {
        tx,
        progress: Mutex::default(),
    });
    app.manage(enricher.clone());
    tauri::async_runtime::spawn(run(app.clone(), enricher, rx));
}
