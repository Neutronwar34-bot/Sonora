use std::path::Path;
use std::sync::{Arc, Mutex};

use sonora_common::settings::Settings;
use sonora_library::Database;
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
}

impl AppState {
    /// `clients_override` is `<app_data>/innertube-clients.json`.
    pub fn new(clients_override: Option<&Path>) -> Self {
        let db = watch::Sender::new(DbState::Opening);
        let ytm = catalog::build(clients_override, db.subscribe());
        Self {
            settings: Mutex::new(Settings::default()),
            db,
            ytm,
        }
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
