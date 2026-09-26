use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use sonora_cache::{AudioCache, ImageCache};
use sonora_common::paths::AppPaths;
use sonora_common::settings::Settings;
use sonora_library::Database;
use sonora_resolver::Resolver;
use sonora_ytm::Ytm;
use tokio::sync::watch;

use crate::catalog;
use crate::error::{AppError, AppResult, ErrorCode};

/// Database lifecycle. The DB opens on a background thread so it never delays
/// the first paint; commands that need it wait for `Ready`.
#[derive(Clone)]
pub enum DbState {
    Opening,
    Ready(Arc<Database>),
    Failed(String),
}

/// Global app state managed by Tauri.
pub struct AppState {
    pub settings: Mutex<Settings>,
    db: watch::Sender<DbState>,
    /// YouTube Music catalog; `None` only if its config couldn't be loaded.
    pub ytm: Option<Ytm>,
    pub resolver: Option<Arc<Resolver>>,
    pub audio_cache: Option<Arc<AudioCache>>,
    pub images: Option<Arc<ImageCache>>,
    /// Directory of custom playlist covers.
    pub covers_dir: Option<PathBuf>,
}

impl AppState {
    pub fn new(paths: Option<&AppPaths>) -> Self {
        let db = watch::Sender::new(DbState::Opening);
        let catalog = catalog::build(paths, &db);
        Self {
            settings: Mutex::new(Settings::default()),
            db,
            ytm: catalog.ytm,
            resolver: catalog.resolver,
            audio_cache: paths.and_then(|p| {
                AudioCache::open(&p.audio_cache(), Some(sonora_cache::audio::DEFAULT_LIMIT))
                    .inspect_err(|e| tracing::error!("audio cache unavailable: {e}"))
                    .ok()
                    .map(Arc::new)
            }),
            images: paths.and_then(|p| {
                let http = sonora_common::http::shared().ok()?.clone();
                ImageCache::open(&p.image_cache(), http, sonora_cache::images::DEFAULT_LIMIT)
                    .inspect_err(|e| tracing::error!("image cache unavailable: {e}"))
                    .ok()
                    .map(Arc::new)
            }),
            covers_dir: paths.map(AppPaths::covers),
        }
    }

    pub fn apply_locale(&self, settings: &Settings) {
        catalog::apply_locale(self.ytm.as_ref(), self.resolver.as_ref(), settings);
    }

    /// Applies storage limits from settings (0 = unlimited).
    pub fn apply_storage(&self, settings: &Settings) {
        if let Some(c) = &self.audio_cache {
            let mb = u64::from(settings.storage.audio_cache_limit_mb);
            c.set_limit((mb > 0).then_some(mb * 1024 * 1024));
        }
        if let Some(images) = &self.images {
            let mb = u64::from(settings.storage.image_cache_limit_mb);
            // 0 = unlimited.
            images.set_limit(if mb > 0 { mb * 1024 * 1024 } else { u64::MAX });
        }
    }

    /// A receiver that tracks the database lifecycle.
    pub fn db_watch(&self) -> watch::Receiver<DbState> {
        self.db.subscribe()
    }

    pub fn set_db(&self, state: DbState) {
        self.db.send_replace(state);
    }

    /// Waits until the database is open.
    pub async fn db(&self) -> AppResult<Arc<Database>> {
        let mut rx = self.db.subscribe();
        let state = rx
            .wait_for(|s| !matches!(s, DbState::Opening))
            .await
            .map_err(|_| AppError::new(ErrorCode::NotReady, "database channel closed"))?
            .clone();
        match state {
            DbState::Ready(db) => Ok(db),
            DbState::Failed(msg) => Err(AppError::new(ErrorCode::Database, msg)),
            DbState::Opening => Err(AppError::new(ErrorCode::NotReady, "database not ready")),
        }
    }
}
