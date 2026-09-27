//! Downloads (see `docs/specs/downloads.md`): destination paths, resumable
//! range downloads and tagging. The persistent queue lives in
//! `sonora-library`; the orchestration (resolver, concurrency, events) in the
//! app crate.

pub mod fetch;
pub mod ffmpeg;
pub mod paths;
pub mod scan;
pub mod tag;

/// Errors produced by this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Common(#[from] sonora_common::Error),
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("server answered HTTP {0}")]
    Status(u16),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("tagging failed: {0}")]
    Tag(#[from] lofty::error::LoftyError),
    #[error("image error: {0}")]
    Image(#[from] image::ImageError),
    #[error("cancelled")]
    Cancelled,
}

impl Error {
    /// Worth retrying later with a fresh URL (network hiccups, expired links).
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Http(_) => true,
            Self::Status(s) => *s == 403 || *s == 410 || *s == 429 || *s >= 500,
            _ => false,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_wraps_common() {
        let e: Error = sonora_common::Error::Other("boom".into()).into();
        assert_eq!(e.to_string(), "boom");
        assert!(Error::Status(403).is_transient());
        assert!(!Error::Status(404).is_transient());
    }
}
