//! Sync with other services (docs/specs/sync.md): the song matcher, the
//! provider trait and playlist files.

pub mod formats;
pub mod matcher;
pub mod mirror;
pub mod oauth;
pub mod pathfinder;
pub mod provider;
pub mod spotify;
pub mod spotify_public;
pub mod youtube_api;
pub mod ytm_provider;

/// Errors produced by this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Common(#[from] sonora_common::Error),
    /// A playlist file that can't be written or read.
    #[error("playlist file: {0}")]
    Format(String),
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
