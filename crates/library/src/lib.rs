//! SQLite storage for the library, playlists, history and settings
//! (see `docs/specs/library.md`).

pub mod api_cache;
pub mod app_state;
pub mod backup;
pub mod cloud_store;
pub mod collection;
mod db;
pub mod downloads;
pub mod fit;
pub mod hidden;
pub mod likes;
pub mod local;
pub mod lyrics;
mod migrations;
pub mod mirror_store;
pub mod mixes;
pub mod origins;
pub mod playlists;
pub mod query;
pub mod releases;
pub mod scrobbles;
pub mod search;
pub mod search_history;
pub mod settings;
pub mod smart;
pub mod stats;
pub mod stream_urls;
pub mod sync_store;
pub mod taste;
pub mod tracks;

pub use db::Database;
pub use rusqlite::Connection;

/// Errors produced by this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Common(#[from] sonora_common::Error),
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("migration error: {0}")]
    Migration(#[from] rusqlite_migration::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("database is closed")]
    Closed,
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_wraps_common() {
        let e: Error = sonora_common::Error::Other("boom".into()).into();
        assert_eq!(e.to_string(), "boom");
    }
}
