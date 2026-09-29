//! Integrations (see `docs/specs/integrations.md`): the operating system's
//! media session (SMTC on Windows, MPRIS on Linux, Now Playing on macOS)
//! through `souvlaki`, SponsorBlock, lyrics, Discord Rich Presence and
//! AcoustID/MusicBrainz metadata.

pub mod discord;
pub mod lyrics;
pub mod media;
pub mod metadata;
pub mod scrobble;
pub mod share;
pub mod sponsorblock;

/// Errors produced by this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Common(#[from] sonora_common::Error),
    #[error("media controls: {0}")]
    Media(String),
    #[error("network: {0}")]
    Http(String),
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
