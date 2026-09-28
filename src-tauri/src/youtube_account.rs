//! YouTube Data API account (docs/specs/sync.md, "YouTube Data API v3"): the
//! user's own Google Cloud OAuth client (desktop app), sign-in with PKCE on a
//! free loopback port, tokens and client secret in the keychain, and the
//! estimated daily quota kept in `app_state` across restarts.

use std::sync::Arc;
use std::time::Duration;

use sonora_common::settings::SettingsPatch;
use sonora_sync::oauth::{self, Pkce, Tokens};
use sonora_sync::provider::ProviderError;
use sonora_sync::youtube_api::{self, QuotaUse, YoutubeApiConfig, YoutubeApiProvider};
use sonora_sync::ytm_provider::YtmProvider;
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::secrets;
use crate::state::AppState;

const LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const QUOTA_KEY: &str = "youtube_api.quota";

fn client_id(app: &AppHandle) -> Result<String, String> {
    let id = app
        .state::<AppState>()
        .settings
        .lock()
        .map_err(|_| "settings lock poisoned".to_owned())?
        .accounts
        .youtube_client_id
        .trim()
        .to_owned();
    if id.is_empty() {
        Err("no YouTube Client ID in settings".into())
    } else {
        Ok(id)
    }
}

fn save_tokens(tokens: &Tokens) {
    match serde_json::to_string(tokens) {
        Ok(json) => {
            if let Err(e) = secrets::set(secrets::YOUTUBE_TOKENS, &json) {
                tracing::warn!("cannot store YouTube tokens: {}", e.message);
            }
        }
        Err(e) => tracing::warn!("cannot encode YouTube tokens: {e}"),
    }
}

async fn save_account(
    app: &AppHandle,
    client_id: Option<String>,
    connected: bool,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut accounts = state
        .settings
        .lock()
        .map_err(|_| "settings lock poisoned".to_owned())?
        .accounts
        .clone();
    if let Some(id) = client_id {
        accounts.youtube_client_id = id;
    }
    accounts.youtube_connected = connected;
    let patch = SettingsPatch {
        accounts: Some(accounts),
        ..SettingsPatch::default()
    };
    crate::commands::settings::settings_set(app.clone(), state, patch)
        .await
        .map(drop)
        .map_err(|e| e.message)
}

fn explain(e: ProviderError) -> String {
    e.to_string()
}

/// Opens Google's consent page and waits for the answer on a free loopback
/// port. Keeps the client ID in settings and the secret in the keychain.
pub async fn sign_in(
    app: &AppHandle,
    client_id: String,
    client_secret: String,
) -> Result<(), String> {
    let (client_id, client_secret) = (client_id.trim().to_owned(), client_secret.trim().to_owned());
    if client_id.is_empty() || client_secret.is_empty() {
        return Err("the Client ID and the client secret are both needed".into());
    }
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}/");
    let pkce = Pkce::new().map_err(explain)?;
    let state = oauth::random_token(16).map_err(explain)?;
    app.opener()
        .open_url(
            youtube_api::authorize_url(&client_id, &pkce, &state, &redirect),
            None::<&str>,
        )
        .map_err(|e| format!("cannot open the browser: {e}"))?;
    let code = oauth::wait_for_code(listener, "/", &state, LOGIN_TIMEOUT)
        .await
        .map_err(explain)?;
    let client = oauth::Client {
        token_url: youtube_api::TOKEN_URL,
        id: &client_id,
        secret: Some(&client_secret),
    };
    let tokens = oauth::exchange_code(
        &reqwest::Client::new(),
        client,
        &code,
        &pkce.verifier,
        &redirect,
    )
    .await
    .map_err(explain)?;
    if tokens.refresh_token.is_none() {
        return Err("Google did not send a refresh token; try again".into());
    }
    secrets::set(secrets::YOUTUBE_CLIENT_SECRET, &client_secret).map_err(|e| e.message)?;
    save_tokens(&tokens);
    save_account(app, Some(client_id), true).await?;
    tracing::info!("YouTube Data API connected");
    Ok(())
}

pub async fn sign_out(app: &AppHandle) -> Result<(), String> {
    secrets::delete(secrets::YOUTUBE_TOKENS);
    secrets::delete(secrets::YOUTUBE_CLIENT_SECRET);
    save_account(app, None, false).await
}

/// A provider with the saved credentials and today's quota use.
#[expect(dead_code, reason = "used by sync jobs (T3.5)")]
pub async fn provider(app: &AppHandle) -> Result<YoutubeApiProvider, String> {
    let tokens: Tokens = secrets::get(secrets::YOUTUBE_TOKENS)
        .and_then(|j| serde_json::from_str(&j).ok())
        .ok_or("YouTube is not connected")?;
    let client_secret =
        secrets::get(secrets::YOUTUBE_CLIENT_SECRET).ok_or("YouTube is not connected")?;
    let state = app.state::<AppState>();
    let ytm = state.ytm.clone().ok_or("catalog client unavailable")?;
    let db = state.db().await.map_err(|e| e.message)?;
    let quota: QuotaUse = db
        .read(|c| sonora_library::app_state::get(c, QUOTA_KEY))
        .ok()
        .flatten()
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or(QuotaUse { day: 0, used: 0 });
    let on_quota = {
        let db = db.clone();
        Arc::new(move |q: &QuotaUse| {
            let (db, json) = (db.clone(), serde_json::to_string(q).unwrap_or_default());
            tauri::async_runtime::spawn(async move {
                if let Err(e) = db
                    .write(move |c| sonora_library::app_state::set(c, QUOTA_KEY, &json))
                    .await
                {
                    tracing::debug!("cannot save the YouTube quota: {e}");
                }
            });
        })
    };
    Ok(YoutubeApiProvider::new(
        reqwest::Client::new(),
        YoutubeApiConfig {
            client_id: client_id(app)?,
            client_secret,
            tokens,
            on_tokens: Arc::new(save_tokens),
            quota,
            on_quota,
        },
        YtmProvider::new(ytm),
    ))
}
