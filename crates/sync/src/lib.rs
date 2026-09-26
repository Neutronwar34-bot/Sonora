//! Sync with other services (docs/specs/sync.md). F2: the song matcher.

pub mod matcher;

/// Errors produced by this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Common(#[from] sonora_common::Error),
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
