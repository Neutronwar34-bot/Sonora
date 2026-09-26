//! Secrets (tokens, session keys) in the OS keychain via `keyring`: Windows
//! Credential Manager, macOS Keychain, Secret Service on Linux. Never in
//! SQLite or settings.

use crate::error::{AppError, AppResult};

const SERVICE: &str = "app.sonora.player";

pub const LASTFM_SECRET: &str = "lastfm.secret";
pub const LASTFM_SESSION: &str = "lastfm.session";
pub const LISTENBRAINZ_TOKEN: &str = "listenbrainz.token";

fn entry(name: &str) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, name)
}

pub fn get(name: &str) -> Option<String> {
    match entry(name).and_then(|e| e.get_password()) {
        Ok(v) => Some(v),
        Err(keyring::Error::NoEntry) => None,
        Err(e) => {
            tracing::warn!(name, "keychain read failed: {e}");
            None
        }
    }
}

pub fn set(name: &str, value: &str) -> AppResult<()> {
    entry(name)
        .and_then(|e| e.set_password(value))
        .map_err(|e| AppError::internal(format!("keychain: {e}")))
}

pub fn delete(name: &str) {
    match entry(name).and_then(|e| e.delete_credential()) {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(e) => tracing::warn!(name, "keychain delete failed: {e}"),
    }
}
