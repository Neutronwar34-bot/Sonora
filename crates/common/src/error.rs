/// Errors shared by all Sonora crates.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[cfg(feature = "native")]
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("no suitable directory for {0}")]
    NoDirectory(&'static str),
    #[error("logging init failed: {0}")]
    Logging(String),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;
