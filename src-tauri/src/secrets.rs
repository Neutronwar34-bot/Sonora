//! Secrets (tokens, session keys, cookies) in the OS keychain via `keyring`:
//! Windows Credential Manager, macOS Keychain, Secret Service on Linux. Never
//! in SQLite or settings. Values longer than one credential allows (Windows
//! caps them at 2560 bytes; browser cookies are often longer) are split into
//! numbered parts.

use crate::error::{AppError, AppResult};

const SERVICE: &str = "app.sonora.player";
/// Characters per stored part (UTF-16 on Windows: 2 bytes each, under 2560).
const PART: usize = 1200;
/// First part of a split value: `parts:<n>` followed by nothing else.
const SPLIT_PREFIX: &str = "parts:";

pub const LASTFM_SECRET: &str = "lastfm.secret";
pub const LASTFM_SESSION: &str = "lastfm.session";
pub const LISTENBRAINZ_TOKEN: &str = "listenbrainz.token";
/// music.youtube.com cookies of the signed-in session.
pub const YTM_COOKIE: &str = "ytm.cookie";
/// Spotify OAuth tokens (JSON).
pub const SPOTIFY_TOKENS: &str = "spotify.tokens";
/// YouTube Data API OAuth tokens (JSON) and the client secret of the user's project.
pub const YOUTUBE_TOKENS: &str = "youtube.tokens";
pub const YOUTUBE_CLIENT_SECRET: &str = "youtube.client_secret";
/// Sonora cloud session (Supabase access and refresh tokens).
pub const CLOUD_SESSION: &str = "cloud.session";

#[cfg(not(target_os = "android"))]
fn entry(name: &str) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, name)
}

#[cfg(not(target_os = "android"))]
fn read_one(name: &str) -> Option<String> {
    match entry(name).and_then(|e| e.get_password()) {
        Ok(v) => Some(v),
        Err(keyring::Error::NoEntry) => None,
        Err(e) => {
            tracing::warn!(name, "keychain read failed: {e}");
            None
        }
    }
}

#[cfg(not(target_os = "android"))]
fn write_one(name: &str, value: &str) -> AppResult<()> {
    entry(name)
        .and_then(|e| e.set_password(value))
        .map_err(|e| AppError::internal(format!("keychain: {e}")))
}

#[cfg(not(target_os = "android"))]
fn delete_one(name: &str) {
    match entry(name).and_then(|e| e.delete_credential()) {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(e) => tracing::warn!(name, "keychain delete failed: {e}"),
    }
}

// Android has no keyring backend: secrets are files in the app's private
// storage (readable only by Sonora; the system sandboxes it), mode 0600.
#[cfg(target_os = "android")]
fn secret_path(name: &str) -> Option<std::path::PathBuf> {
    let safe = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
    let paths = sonora_common::paths::AppPaths::resolve().ok()?;
    safe.then(|| paths.data.join("secrets").join(format!("{SERVICE}.{name}")))
}

#[cfg(target_os = "android")]
fn read_one(name: &str) -> Option<String> {
    std::fs::read_to_string(secret_path(name)?).ok()
}

#[cfg(target_os = "android")]
fn write_one(name: &str, value: &str) -> AppResult<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let path = secret_path(name).ok_or_else(|| AppError::internal("no secret storage"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| AppError::internal(e.to_string()))?;
    }
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| AppError::internal(e.to_string()))?;
    f.write_all(value.as_bytes())
        .map_err(|e| AppError::internal(e.to_string()))
}

#[cfg(target_os = "android")]
fn delete_one(name: &str) {
    if let Some(p) = secret_path(name) {
        let _ = std::fs::remove_file(p);
    }
}

/// Splits `value` into parts of at most `size` characters.
fn split(value: &str, size: usize) -> Vec<String> {
    let chars: Vec<char> = value.chars().collect();
    chars.chunks(size).map(|c| c.iter().collect()).collect()
}

pub fn get(name: &str) -> Option<String> {
    let first = read_one(name)?;
    let Some(n) = first
        .strip_prefix(SPLIT_PREFIX)
        .and_then(|n| n.parse::<usize>().ok())
    else {
        return Some(first);
    };
    (0..n)
        .map(|i| read_one(&format!("{name}.{i}")))
        .collect::<Option<Vec<_>>>()
        .map(|parts| parts.concat())
}

pub fn set(name: &str, value: &str) -> AppResult<()> {
    delete(name);
    if value.chars().count() <= PART {
        return write_one(name, value);
    }
    let parts = split(value, PART);
    for (i, p) in parts.iter().enumerate() {
        write_one(&format!("{name}.{i}"), p)?;
    }
    write_one(name, &format!("{SPLIT_PREFIX}{}", parts.len()))
}

pub fn delete(name: &str) {
    if let Some(n) = read_one(name)
        .as_deref()
        .and_then(|v| v.strip_prefix(SPLIT_PREFIX))
        .and_then(|n| n.parse::<usize>().ok())
    {
        for i in 0..n {
            delete_one(&format!("{name}.{i}"));
        }
    }
    delete_one(name);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_values_split_into_parts_that_join_back() {
        let value = "é".repeat(2500) + "tail";
        let parts = split(&value, PART);
        assert_eq!(parts.len(), 3);
        assert!(parts.iter().all(|p| p.chars().count() <= PART));
        assert_eq!(parts.concat(), value);
        assert!(split("", PART).is_empty());
    }
}
