//! YouTube Music catalog client over Innertube (see `docs/specs/yt-client.md`).

#[cfg(feature = "net")]
pub mod auth;
pub mod browse;
#[cfg(feature = "net")]
mod catalog;
#[cfg(feature = "net")]
pub mod client;
pub mod config;
pub mod nav;
pub mod parse;
pub mod search;
pub mod watch;

pub use browse::{HomePage, HomeShelf, MoodCategory, MoodSection, PlaylistPage};
#[cfg(feature = "net")]
pub use catalog::*;
#[cfg(feature = "net")]
pub use client::{InnertubeClient, Locale};
pub use search::{SearchFilter, SearchPage, Suggestions};
pub use watch::WatchPlaylist;

/// Errors produced by this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Common(#[from] sonora_common::Error),
    #[cfg(feature = "net")]
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("YouTube Music answered HTTP {0}")]
    Status(u16),
    #[error("YouTube Music kept failing after retries")]
    Exhausted,
    #[error("invalid client config: {0}")]
    Config(String),
    /// Missing or rejected YouTube Music session.
    #[error("session: {0}")]
    Auth(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Cache lifetimes (seconds) from the spec.
pub mod ttl {
    pub const SEARCH: i64 = 10 * 60;
    pub const ARTIST: i64 = 24 * 3600;
    pub const ALBUM: i64 = 24 * 3600;
    pub const PLAYLIST: i64 = 6 * 3600;
    pub const HOME: i64 = 3600;
    pub const CHARTS: i64 = 6 * 3600;
    pub const NEW_RELEASES: i64 = 6 * 3600;
    pub const MOODS: i64 = 24 * 3600;
}

