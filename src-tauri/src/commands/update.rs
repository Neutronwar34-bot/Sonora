//! In-app updates from the GitHub releases (`latest.json`, published by
//! scripts/release-github.mjs). PC: Tauri's updater downloads the installer,
//! checks it against the public key in `tauri.conf.json`, installs it and
//! restarts. Android: the APK named under `android` in the same file is
//! downloaded, checked against its SHA-256, and handed to Android's
//! installer (Android also checks it is signed like the installed app).

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;

use crate::error::{AppError, AppResult, ErrorCode};

/// Where Sonora looks for updates unless Settings names another address.
pub const DEFAULT_URL: &str =
    "https://github.com/Neutronwar34-bot/Sonora/releases/latest/download/latest.json";

#[derive(Debug, Clone, Serialize, Type)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Option<String>,
}

fn url_or_default(url: &str) -> String {
    let url = url.trim();
    if url.is_empty() {
        DEFAULT_URL.to_owned()
    } else {
        url.to_owned()
    }
}

/// The address Sonora checks by default.
#[tauri::command]
#[specta::specta]
pub fn update_default_url() -> String {
    DEFAULT_URL.to_owned()
}

#[cfg(desktop)]
fn updater(app: &AppHandle, url: &str) -> AppResult<tauri_plugin_updater::Updater> {
    use tauri_plugin_updater::UpdaterExt;
    let endpoint = url_or_default(url)
        .parse()
        .ok()
        .filter(|u: &tauri::Url| u.scheme() == "https")
        .ok_or_else(|| {
            AppError::new(ErrorCode::InvalidInput, "the update address must be https")
        })?;
    app.updater_builder()
        .endpoints(vec![endpoint])
        .and_then(tauri_plugin_updater::UpdaterBuilder::build)
        .map_err(|e| AppError::internal(e.to_string()))
}

/// The phone's part of `latest.json`.
#[derive(Debug, Deserialize)]
#[cfg_attr(desktop, allow(dead_code))]
struct AndroidRelease {
    url: String,
    sha256: String,
}

#[derive(Debug, Deserialize)]
#[cfg_attr(desktop, allow(dead_code))]
struct Manifest {
    version: String,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    android: Option<AndroidRelease>,
}

/// "0.3.1" → (0, 3, 1); a leading "v" is fine.
fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let mut parts = v.trim().trim_start_matches('v').split(['.', '-', '+']);
    Some((
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next().unwrap_or("0").parse().ok()?,
    ))
}

#[cfg_attr(desktop, allow(dead_code))]
fn is_newer(remote: &str, current: &str) -> bool {
    matches!((parse_version(remote), parse_version(current)), (Some(r), Some(c)) if r > c)
}

#[cfg_attr(desktop, allow(dead_code))]
async fn manifest(url: &str) -> AppResult<Manifest> {
    let body = sonora_common::http::client()
        .get(url_or_default(url))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| AppError::new(ErrorCode::Network, e.to_string()))?
        .text()
        .await
        .map_err(|e| AppError::new(ErrorCode::Network, e.to_string()))?;
    serde_json::from_str(&body).map_err(|e| AppError::new(ErrorCode::Network, e.to_string()))
}

/// Looks for a newer version (empty `url`: the GitHub releases).
#[tauri::command]
#[specta::specta]
pub async fn update_check(app: AppHandle, url: String) -> AppResult<Option<UpdateInfo>> {
    #[cfg(desktop)]
    {
        let update = updater(&app, &url)?
            .check()
            .await
            .map_err(|e| AppError::new(ErrorCode::Network, e.to_string()))?;
        Ok(update.map(|u| UpdateInfo {
            version: u.version,
            notes: u.body,
        }))
    }
    #[cfg(not(desktop))]
    {
        let current = app.package_info().version.to_string();
        let m = manifest(&url).await?;
        Ok(
            (m.android.is_some() && is_newer(&m.version, &current)).then(|| UpdateInfo {
                version: m.version,
                notes: m.notes,
            }),
        )
    }
}

/// Downloads, checks and installs the update. PC: restarts into the new
/// version. Android: opens the installer; `false` means Android first asked
/// to allow installing apps from Sonora (try again after allowing it).
#[tauri::command]
#[specta::specta]
pub async fn update_install(app: AppHandle, url: String) -> AppResult<bool> {
    #[cfg(desktop)]
    {
        let Some(update) = updater(&app, &url)?
            .check()
            .await
            .map_err(|e| AppError::new(ErrorCode::Network, e.to_string()))?
        else {
            return Ok(true);
        };
        update
            .download_and_install(|_, _| {}, || {})
            .await
            .map_err(|e| AppError::internal(e.to_string()))?;
        app.restart();
    }
    #[cfg(not(desktop))]
    {
        use sha2::{Digest, Sha256};
        use tauri::Manager;
        let m = manifest(&url).await?;
        let Some(apk) = m.android else {
            return Ok(true);
        };
        let bytes = sonora_common::http::client()
            .get(&apk.url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| AppError::new(ErrorCode::Network, e.to_string()))?
            .bytes()
            .await
            .map_err(|e| AppError::new(ErrorCode::Network, e.to_string()))?;
        let got: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if !got.eq_ignore_ascii_case(apk.sha256.trim()) {
            return Err(AppError::new(
                ErrorCode::InvalidInput,
                "the downloaded update doesn't match its checksum",
            ));
        }
        // In the cache folder the installer may read (the FileProvider).
        let dir = app
            .path()
            .app_cache_dir()
            .map_err(|e| AppError::internal(e.to_string()))?
            .join("updates");
        std::fs::create_dir_all(&dir).map_err(|e| AppError::internal(e.to_string()))?;
        let file = dir.join(format!("Sonora-{}.apk", m.version));
        std::fs::write(&file, &bytes).map_err(|e| AppError::internal(e.to_string()))?;
        let path = file.to_string_lossy().into_owned();
        tauri::async_runtime::spawn_blocking(move || crate::android_media::install_apk(&path))
            .await
            .map_err(|e| AppError::internal(e.to_string()))?
            .map_err(|e| AppError::internal(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("0.3.1", "0.3.0"));
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(!is_newer("0.3.0", "0.3.0"));
        assert!(!is_newer("0.2.9", "0.3.0"));
        assert!(!is_newer("nada", "0.3.0"));
        assert_eq!(url_or_default("  "), DEFAULT_URL);
    }

    #[test]
    fn the_phone_part_is_read_from_latest_json() {
        let m: Manifest = serde_json::from_str(
            r#"{"version":"0.3.1","notes":"x","pub_date":"2026-10-22T00:00:00Z",
                "platforms":{"windows-x86_64":{"signature":"s","url":"u"}},
                "android":{"url":"https://x/Sonora-0.3.1.apk","sha256":"ab"}}"#,
        )
        .unwrap();
        assert_eq!(m.version, "0.3.1");
        assert_eq!(m.android.unwrap().sha256, "ab");
    }
}
