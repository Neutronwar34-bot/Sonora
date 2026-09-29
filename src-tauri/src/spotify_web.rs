//! Spotify without Premium or a developer app (docs/specs/base-platform.md):
//! the user signs in to the Spotify web player in a Sonora window, and a
//! hidden window with the web player hands its own access token to Sonora.
//! The token is the one Spotify's web player gets for itself (with its own
//! TOTP and client token), so Sonora never re-implements those mechanisms.
//! A small script, injected before the page's own scripts, reports each
//! token by starting a navigation to `https://sonora-bridge.invalid/…` that
//! Sonora reads and cancels. The window closes once it has a token.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Deserialize;
use sonora_sync::provider::{BoxFuture, ProviderError, ProviderResult};
use sonora_sync::spotify::TokenSource;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::Notify;

const LOGIN_WINDOW: &str = "spotify-login";
const BRIDGE_WINDOW: &str = "spotify-bridge";
const LOGIN_URL: &str =
    "https://accounts.spotify.com/login?continue=https%3A%2F%2Fopen.spotify.com%2F";
const PLAYER_URL: &str = "https://open.spotify.com/";
const BRIDGE_HOST: &str = "sonora-bridge.invalid";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const TOKEN_TIMEOUT: Duration = Duration::from_secs(45);
/// A token is renewed when it has less than this left.
const MARGIN_MS: i64 = 5 * 60 * 1000;

/// Injected before the web player's scripts: reports the access token the
/// page uses. Since 2026 the page embeds its first token (the "session"
/// element) and only calls `/api/token` to renew it, so the token is taken
/// from (1) that element, (2) the `Authorization: Bearer` header of the
/// page's own API requests, and (3) `/api/token` answers.
const BRIDGE_JS: &str = r#"(() => {
  if (window.__sonoraBridge) return;
  window.__sonoraBridge = true;
  let last = "";
  const send = (token, expiresAt, anonymous) => {
    if (!token || token === last) return;
    last = token;
    const data = { accessToken: token, expiresAt: expiresAt || 0, anonymous: !!anonymous };
    try {
      location.assign("https://sonora-bridge.invalid/token#" + encodeURIComponent(JSON.stringify(data)));
    } catch (_) {}
  };
  const report = (j) => {
    if (j && j.accessToken) send(j.accessToken, j.accessTokenExpirationTimestampMs, j.isAnonymous);
  };
  // Tokens seen only in headers: assume the usual hour, minus a margin.
  const fromHeader = (value) => {
    const m = /^Bearer\s+(\S+)/i.exec(String(value || ""));
    if (m) send(m[1], Date.now() + 50 * 60 * 1000, false);
  };
  const spotifyApi = (u) => /(^|\.)(spotify\.com|spotifycdn\.com)/.test(new URL(u, location.href).hostname);
  const isToken = (u) => typeof u === "string" && /\/api\/token\b|get_access_token/.test(u);
  const readSession = () => {
    const el = document.getElementById("session");
    if (!el) return;
    const text = el.textContent || "";
    for (const parse of [(t) => JSON.parse(t), (t) => JSON.parse(atob(t))]) {
      try {
        report(parse(text));
        return;
      } catch (_) {}
    }
  };
  document.addEventListener("DOMContentLoaded", readSession);
  const origFetch = window.fetch;
  window.fetch = function (input, init) {
    try {
      const url = typeof input === "string" ? input : (input && input.url) || "";
      const headers = new Headers((init && init.headers) || (input && input.headers) || {});
      if (url && spotifyApi(url)) fromHeader(headers.get("authorization"));
      const p = origFetch.apply(this, arguments);
      if (isToken(url)) p.then((r) => r.clone().json()).then(report).catch(() => {});
      return p;
    } catch (_) {
      return origFetch.apply(this, arguments);
    }
  };
  const open = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function (method, url) {
    if (isToken(String(url))) {
      this.addEventListener("load", () => {
        try { report(JSON.parse(this.responseText)); } catch (_) {}
      });
    }
    return open.apply(this, arguments);
  };
  const setHeader = XMLHttpRequest.prototype.setRequestHeader;
  XMLHttpRequest.prototype.setRequestHeader = function (name, value) {
    if (String(name).toLowerCase() === "authorization") fromHeader(value);
    return setHeader.apply(this, arguments);
  };
})();"#;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reported {
    access_token: String,
    expires_at: i64,
    anonymous: bool,
}

#[derive(Default)]
struct Current {
    token: Option<Reported>,
}

/// Token source backed by the hidden web player window.
pub struct WebSession {
    app: AppHandle,
    current: Mutex<Current>,
    arrived: Notify,
    /// Serializes window openings.
    opening: tokio::sync::Mutex<()>,
}

fn now_ms() -> i64 {
    sonora_common::cache::unix_now() * 1000
}

/// The JSON a bridge URL carries, if `url` is one.
fn bridge_payload(url: &tauri::Url) -> Option<Reported> {
    if url.host_str() != Some(BRIDGE_HOST) || url.path() != "/token" {
        return None;
    }
    let raw = url.fragment()?;
    let json: String = url::form_urlencoded::parse(format!("x={raw}").as_bytes())
        .find(|(k, _)| k == "x")
        .map(|(_, v)| v.into_owned())?;
    serde_json::from_str(&json).ok()
}

impl WebSession {
    fn new(app: AppHandle) -> Self {
        Self {
            app,
            current: Mutex::default(),
            arrived: Notify::new(),
            opening: tokio::sync::Mutex::new(()),
        }
    }

    fn valid(&self) -> Option<Reported> {
        let current = self.current.lock().unwrap_or_else(|p| p.into_inner());
        current
            .token
            .clone()
            .filter(|t| t.expires_at - now_ms() > MARGIN_MS)
    }

    fn store(&self, token: Reported) {
        self.current.lock().unwrap_or_else(|p| p.into_inner()).token = Some(token);
        self.arrived.notify_waiters();
    }

    /// Opens the hidden web player and waits for the token it gets.
    async fn fetch_token(self: &Arc<Self>) -> ProviderResult<Reported> {
        let _guard = self.opening.lock().await;
        if let Some(t) = self.valid() {
            return Ok(t);
        }
        self.current.lock().unwrap_or_else(|p| p.into_inner()).token = None;
        let waiter = self.arrived.notified();
        tokio::pin!(waiter);
        waiter.as_mut().enable();
        if let Some(w) = self.app.get_webview_window(BRIDGE_WINDOW) {
            let _ = w.close();
        }
        let url: tauri::Url = PLAYER_URL
            .parse()
            .map_err(|e| ProviderError::Other(format!("{e}")))?;
        let session = Arc::clone(self);
        let window = WebviewWindowBuilder::new(&self.app, BRIDGE_WINDOW, WebviewUrl::External(url))
            .title("Spotify")
            .visible(false)
            .inner_size(800.0, 600.0)
            .initialization_script(BRIDGE_JS)
            .on_navigation(move |url| {
                if let Some(token) = bridge_payload(url) {
                    session.store(token);
                    return false;
                }
                url.host_str() != Some(BRIDGE_HOST)
            })
            .build()
            .map_err(|e| ProviderError::Other(e.to_string()))?;
        let got = tokio::time::timeout(TOKEN_TIMEOUT, waiter).await;
        // The window is only needed to get the token.
        let _ = window.close();
        if got.is_err() {
            return Err(ProviderError::Other(
                "the Spotify web player did not answer".into(),
            ));
        }
        let token = self
            .current
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .token
            .clone()
            .ok_or(ProviderError::NotSignedIn)?;
        if token.anonymous {
            return Err(ProviderError::NotSignedIn);
        }
        Ok(token)
    }
}

/// Handle given to providers: shares one session per app.
pub struct WebTokens(Arc<WebSession>);

impl TokenSource for WebTokens {
    fn token(&self, refresh: bool) -> BoxFuture<'_, ProviderResult<String>> {
        Box::pin(async move {
            if !refresh && let Some(t) = self.0.valid() {
                if t.anonymous {
                    return Err(ProviderError::NotSignedIn);
                }
                return Ok(t.access_token);
            }
            if refresh {
                self.0
                    .current
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .token = None;
            }
            Ok(self.0.fetch_token().await?.access_token)
        })
    }
}

/// The app-wide session (created on first use).
pub fn tokens(app: &AppHandle) -> Arc<WebTokens> {
    if let Some(t) = app.try_state::<Arc<WebTokens>>() {
        return t.inner().clone();
    }
    let t = Arc::new(WebTokens(Arc::new(WebSession::new(app.clone()))));
    app.manage(t.clone());
    // `manage` keeps the first value if two callers race.
    app.state::<Arc<WebTokens>>().inner().clone()
}

/// Opens Spotify's sign-in page and waits until the web player session
/// exists (the `sp_dc` cookie). The window closes by itself.
pub async fn sign_in_window(app: &AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(LOGIN_WINDOW) {
        let _ = w.set_focus();
        return Err("the sign-in window is already open".into());
    }
    let url = LOGIN_URL.parse().map_err(|e| format!("{e}"))?;
    let window = WebviewWindowBuilder::new(app, LOGIN_WINDOW, WebviewUrl::External(url))
        .title("Spotify")
        .inner_size(480.0, 760.0)
        .build()
        .map_err(|e| e.to_string())?;
    let player: tauri::Url = PLAYER_URL.parse().map_err(|e| format!("{e}"))?;
    let started = std::time::Instant::now();
    loop {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        if app.get_webview_window(LOGIN_WINDOW).is_none() {
            return Err("the sign-in window was closed".into());
        }
        if started.elapsed() > LOGIN_TIMEOUT {
            let _ = window.close();
            return Err("sign-in timed out".into());
        }
        // Off the main thread: it can deadlock there on Windows.
        let Ok(cookies) = window.cookies_for_url(player.clone()) else {
            continue;
        };
        if cookies
            .iter()
            .any(|c| c.name() == "sp_dc" && !c.value().is_empty())
        {
            let _ = window.close();
            return Ok(());
        }
    }
}

/// Signs out of the web player session: loads Spotify's logout page in a
/// hidden window, which clears the session cookies.
pub async fn sign_out(app: &AppHandle) {
    if let Some(t) = app.try_state::<Arc<WebTokens>>() {
        t.0.current.lock().unwrap_or_else(|p| p.into_inner()).token = None;
    }
    let Ok(url) = "https://www.spotify.com/logout/".parse() else {
        return;
    };
    if let Ok(w) = WebviewWindowBuilder::new(app, "spotify-logout", WebviewUrl::External(url))
        .visible(false)
        .build()
    {
        tokio::time::sleep(Duration::from_secs(8)).await;
        let _ = w.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_urls_carry_the_token() {
        let data = r#"{"accessToken":"BQ-abc","expiresAt":1790000000000,"anonymous":false}"#;
        let encoded: String = url::form_urlencoded::byte_serialize(data.as_bytes()).collect();
        let url: tauri::Url = format!("https://sonora-bridge.invalid/token#{encoded}")
            .parse()
            .unwrap();
        let t = bridge_payload(&url).unwrap();
        assert_eq!(t.access_token, "BQ-abc");
        assert_eq!(t.expires_at, 1_790_000_000_000);
        assert!(!t.anonymous);

        let other: tauri::Url = "https://open.spotify.com/#x".parse().unwrap();
        assert!(bridge_payload(&other).is_none());
        let wrong_path: tauri::Url = "https://sonora-bridge.invalid/other#x".parse().unwrap();
        assert!(bridge_payload(&wrong_path).is_none());
    }

    #[test]
    fn the_script_reports_through_the_bridge_host() {
        assert!(BRIDGE_JS.contains(BRIDGE_HOST));
        assert!(BRIDGE_JS.contains("accessTokenExpirationTimestampMs"));
    }
}
