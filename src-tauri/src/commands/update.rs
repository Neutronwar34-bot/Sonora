//! Optional updater (T3.14): checks a `latest.json` published with the
//! GitHub releases of the user's repository (see `.github/workflows/release.yml`).
//! There is no built-in address; Settings keeps the one the user enters.
//! Updates are verified with the public key in `tauri.conf.json`.

// The updater is desktop only; on phones the commands answer "nothing new".
#![cfg_attr(mobile, allow(unused_imports))]

use serde::Serialize;
use specta::Type;
use tauri::AppHandle;

use crate::error::{AppError, AppResult, ErrorCode};

#[derive(Debug, Clone, Serialize, Type)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Option<String>,
}

#[cfg(desktop)]
fn updater(app: &AppHandle, url: &str) -> AppResult<tauri_plugin_updater::Updater> {
    use tauri_plugin_updater::UpdaterExt;
    let endpoint = url
        .trim()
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

/// Looks for a newer version at `url` (a `latest.json`).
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
        let _ = (app, url);
        Ok(None)
    }
}

/// Downloads, verifies and installs the update at `url`, then restarts.
#[tauri::command]
#[specta::specta]
pub async fn update_install(app: AppHandle, url: String) -> AppResult<()> {
    #[cfg(desktop)]
    {
        let Some(update) = updater(&app, &url)?
            .check()
            .await
            .map_err(|e| AppError::new(ErrorCode::Network, e.to_string()))?
        else {
            return Ok(());
        };
        update
            .download_and_install(|_, _| {}, || {})
            .await
            .map_err(|e| AppError::internal(e.to_string()))?;
        app.restart();
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, url);
        Ok(())
    }
}
