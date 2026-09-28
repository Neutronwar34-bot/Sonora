//! Scrobbling accounts (see `docs/specs/ipc-contract.md`). User names go to
//! the `accounts` settings (so every view updates); secrets to the keychain.

use std::sync::Arc;

use serde::Serialize;
use sonora_common::settings::SettingsPatch;
use specta::Type;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::scrobble::{ScrobbleService, Scrobbler};
use crate::state::AppState;

type S<'a> = State<'a, Arc<Scrobbler>>;

#[derive(Debug, Clone, Serialize, Type)]
pub struct ServiceStatus {
    pub user: Option<String>,
    /// Listens waiting to be sent.
    pub pending: u32,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct ScrobbleStatus {
    pub lastfm: ServiceStatus,
    pub listenbrainz: ServiceStatus,
}

fn network(message: String) -> AppError {
    AppError::new(ErrorCode::Network, message)
}

async fn save_accounts(
    app: &AppHandle,
    edit: impl FnOnce(&mut sonora_common::settings::AccountSettings),
) -> AppResult<()> {
    let state = app.state::<AppState>();
    let mut accounts = state
        .settings
        .lock()
        .map_err(|_| AppError::internal("settings lock poisoned"))?
        .accounts
        .clone();
    edit(&mut accounts);
    let patch = SettingsPatch {
        accounts: Some(accounts),
        ..SettingsPatch::default()
    };
    crate::commands::settings::settings_set(app.clone(), state, patch).await?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn scrobble_status(
    state: State<'_, AppState>,
    scrobbler: S<'_>,
) -> AppResult<ScrobbleStatus> {
    let accounts = state
        .settings
        .lock()
        .map_err(|_| AppError::internal("settings lock poisoned"))?
        .accounts
        .clone();
    Ok(ScrobbleStatus {
        lastfm: ServiceStatus {
            user: accounts.lastfm_user,
            pending: scrobbler.pending_count(ScrobbleService::Lastfm).await,
        },
        listenbrainz: ServiceStatus {
            user: accounts.listenbrainz_user,
            pending: scrobbler.pending_count(ScrobbleService::Listenbrainz).await,
        },
    })
}

/// Last.fm, step 1: opens the browser page where the user approves Sonora
/// (and returns its address).
#[tauri::command]
#[specta::specta]
pub async fn scrobble_lastfm_begin(
    app: AppHandle,
    scrobbler: S<'_>,
    api_key: String,
    api_secret: String,
) -> AppResult<String> {
    if api_key.trim().is_empty() || api_secret.trim().is_empty() {
        return Err(AppError::new(
            ErrorCode::InvalidInput,
            "API key and secret are required",
        ));
    }
    let url = scrobbler
        .lastfm_begin(api_key, api_secret)
        .await
        .map_err(network)?;
    if let Err(e) = app.opener().open_url(&url, None::<&str>) {
        tracing::warn!("cannot open the browser: {e}");
    }
    Ok(url)
}

/// Last.fm, step 2: once approved, stores the session.
#[tauri::command]
#[specta::specta]
pub async fn scrobble_lastfm_finish(app: AppHandle, scrobbler: S<'_>) -> AppResult<String> {
    let (api_key, user) = scrobbler.lastfm_finish().await.map_err(network)?;
    let name = user.clone();
    save_accounts(&app, move |a| {
        a.lastfm_api_key = api_key;
        a.lastfm_user = Some(name);
    })
    .await?;
    Ok(user)
}

#[tauri::command]
#[specta::specta]
pub async fn scrobble_listenbrainz_connect(
    app: AppHandle,
    scrobbler: S<'_>,
    token: String,
) -> AppResult<String> {
    let user = scrobbler
        .listenbrainz_connect(&token)
        .await
        .map_err(network)?;
    let name = user.clone();
    save_accounts(&app, move |a| a.listenbrainz_user = Some(name)).await?;
    Ok(user)
}

#[tauri::command]
#[specta::specta]
pub async fn scrobble_disconnect(
    app: AppHandle,
    scrobbler: S<'_>,
    service: ScrobbleService,
) -> AppResult<()> {
    scrobbler.disconnect(service).await;
    save_accounts(&app, move |a| match service {
        ScrobbleService::Lastfm => a.lastfm_user = None,
        ScrobbleService::Listenbrainz => a.listenbrainz_user = None,
    })
    .await
}

/// State of the Discord Rich Presence connection.
#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DiscordState {
    /// Disabled or without an application ID.
    Off,
    /// Enabled, waiting for Discord to be open.
    Waiting,
    Connected,
}

#[tauri::command]
#[specta::specta]
pub fn discord_status(app: AppHandle) -> DiscordState {
    use sonora_integrations::discord::Status;
    let Some(discord) = app.try_state::<Arc<crate::discord::Discord>>() else {
        return DiscordState::Off;
    };
    match discord.status() {
        Status::Off => DiscordState::Off,
        Status::Waiting => DiscordState::Waiting,
        Status::Connected => DiscordState::Connected,
    }
}
