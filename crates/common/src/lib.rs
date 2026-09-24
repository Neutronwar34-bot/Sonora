//! Shared domain types, errors, HTTP client, app paths and logging setup.

pub mod cache;
pub mod error;
pub mod http;
pub mod logging;
pub mod models;
pub mod paths;
pub mod settings;
pub mod stream;

pub use error::{Error, Result};
pub use models::*;
