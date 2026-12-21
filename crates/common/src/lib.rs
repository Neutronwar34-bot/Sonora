//! Shared domain types, errors, HTTP client, app paths and logging setup.

pub mod cache;
pub mod error;
#[cfg(feature = "native")]
pub mod http;
#[cfg(feature = "native")]
pub mod logging;
pub mod models;
#[cfg(feature = "native")]
pub mod paths;
pub mod settings;
pub mod stream;

pub use error::{Error, Result};
pub use models::*;
