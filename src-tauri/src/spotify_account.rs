//! Spotify account (docs/specs/sync.md, "Spotify"): the user's own app
//! Client ID, sign-in with OAuth PKCE on the loopback address, tokens in the
//! keychain and a ready-to-use provider for sync jobs.

use std::sync::Arc;
use std::time::Duration;

use sonora_common::settings::SettingsPatch;
use sonora_sync::oauth::{self, Pkce, Tokens};
use sonora_sync::provider::ProviderError;
use sonora_sync::spotify::{self, SpotifyProvider};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

use crate::secrets;
use crate::state::AppState;

/// How long the browser has to come back with the code.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

fn client_id(app: &AppHandle) -> Result<String, String> {
    let id = app
        .state::<AppState>()
        .settings
        .lock()
        .map_err(|_| "settings lock poisoned".to_owned())?
        .accounts
        .spotify_client_id
        .trim()
        .to_owned();
    if id.is_empty() {
        Err("no Spotify Client ID in settings".into())
    } else {
        Ok(id)
    }
}

fn saved_tokens() -> Option<Tokens> {
    serde_json::from_str(&secrets::get(secrets::SPOTIFY_TOKENS)?).ok()
}

fn save_tokens(tokens: &Tokens) {
    match serde_json::to_string(tokens) {
        Ok(json) => {
            if let Err(e) = secrets::set(secrets::SPOTIFY_TOKENS, &json) {
                tracing::warn!("cannot store Spotify tokens: {}", e.message);
            }
        }
        Err(e) => tracing::warn!("cannot encode Spotify tokens: {e}"),
    }
}

async fn save_user(app: &AppHandle, user: Option<String>) -> Result<(), String> {
    save_account(app, user, false).await
}

async fn save_account(app: &AppHandle, user: Option<String>, web: bool) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut accounts = state
        .settings
        .lock()
        .map_err(|_| "settings lock poisoned".to_owned())?
        .accounts
        .clone();
    accounts.spotify_user = user;
    accounts.spotify_web = web;
    let patch = SettingsPatch {
        accounts: Some(accounts),
        ..SettingsPatch::default()
    };
    crate::commands::settings::settings_set(app.clone(), state, patch)
        .await
        .map(drop)
        .map_err(|e| e.message)
}

fn via_web(app: &AppHandle) -> bool {
    app.state::<AppState>()
        .settings
        .lock()
        .map(|s| s.accounts.spotify_web)
        .unwrap_or(false)
}

/// A provider for the connected account: the web player session or the
/// OAuth tokens of the user's app.
pub fn provider(app: &AppHandle) -> Result<SpotifyProvider, String> {
    if via_web(app) {
        return Ok(web_provider(app));
    }
    let tokens = saved_tokens().ok_or("Spotify is not connected")?;
    Ok(SpotifyProvider::new(
        sonora_common::http::client(),
        client_id(app)?,
        tokens,
        Arc::new(save_tokens),
    ))
}

fn web_provider(app: &AppHandle) -> SpotifyProvider {
    SpotifyProvider::with_source(
        sonora_common::http::client(),
        crate::spotify_web::tokens(app),
    )
}

/// Connects through the Spotify web player (free accounts included, no
/// developer app). Returns the account name.
pub async fn sign_in_web(app: &AppHandle) -> Result<String, String> {
    crate::spotify_web::sign_in_window(app)
        .await
        .inspect_err(|e| tracing::warn!("Spotify sign-in window: {e}"))?;
    tracing::info!("Spotify session found; getting the web player token");
    let name = web_provider(app)
        .account_name()
        .await
        .map_err(explain)
        .inspect_err(|e| tracing::warn!("Spotify account check failed: {e}"))?;
    save_account(app, Some(name.clone()), true).await?;
    tracing::info!("Spotify connected through the web player");
    Ok(name)
}

/// Human message for the errors a user can act on.
fn explain(e: ProviderError) -> String {
    match e {
        ProviderError::Forbidden(text) if text.to_lowercase().contains("premium") => {
            "Spotify requires the owner of the developer app to have Premium".into()
        }
        ProviderError::Forbidden(text) => format!("Spotify refused the request: {text}"),
        other => other.to_string(),
    }
}

/// Opens the browser on Spotify's consent page and waits for the answer on
/// `127.0.0.1:43210`. Returns the account name.
pub async fn sign_in(app: &AppHandle) -> Result<String, String> {
    let client_id = client_id(app)?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", spotify::REDIRECT_PORT))
        .await
        .map_err(|e| format!("port {} is busy: {e}", spotify::REDIRECT_PORT))?;
    let pkce = Pkce::new().map_err(explain)?;
    let state = oauth::random_token(16).map_err(explain)?;
    let url = spotify::authorize_url(&client_id, &pkce, &state);
    app.opener()
        .open_url(&url, None::<&str>)
        .map_err(|e| format!("cannot open the browser: {e}"))?;
    let code = oauth::wait_for_code(listener, spotify::REDIRECT_PATH, &state, LOGIN_TIMEOUT)
        .await
        .map_err(explain)?;
    let http = sonora_common::http::client();
    let client = oauth::Client {
        token_url: spotify::TOKEN_URL,
        id: &client_id,
        secret: None,
    };
    let tokens = oauth::exchange_code(
        &http,
        client,
        &code,
        &pkce.verifier,
        &spotify::redirect_uri(),
    )
    .await
    .map_err(explain)?;
    save_tokens(&tokens);
    let provider = SpotifyProvider::new(http, client_id, tokens, Arc::new(save_tokens));
    let name = match provider.account_name().await {
        Ok(name) => name,
        Err(e) => {
            secrets::delete(secrets::SPOTIFY_TOKENS);
            return Err(explain(e));
        }
    };
    save_user(app, Some(name.clone())).await?;
    tracing::info!("Spotify connected");
    Ok(name)
}

pub async fn sign_out(app: &AppHandle) -> Result<(), String> {
    secrets::delete(secrets::SPOTIFY_TOKENS);
    if via_web(app) {
        crate::spotify_web::sign_out(app).await;
    }
    save_user(app, None).await
}
