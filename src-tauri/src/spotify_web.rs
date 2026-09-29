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
/// How long to wait for the client token once the access token is known.
const CLIENT_TOKEN_WAIT: Duration = Duration::from_secs(12);
/// A token is renewed when it has less than this left.
const MARGIN_MS: i64 = 5 * 60 * 1000;

/// Injected before the web player's scripts: reports the access token the
/// page uses, with its client token (Spotify's own API wants both). Since 2026 the page embeds its first token (the "session"
/// element) and only calls `/api/token` to renew it, so the token is taken
/// from (1) that element, (2) the `Authorization: Bearer` header of the
/// page's own API requests, and (3) `/api/token` answers.
const BRIDGE_JS: &str = r#"(() => {
  if (window.__sonoraBridge) return;
  window.__sonoraBridge = true;
  let last = "";
  let tok = null;
  let clientToken = "";
  let appVersion = "";
  const flush = () => {
    if (!tok) return;
    const key = tok.accessToken + "|" + clientToken;
    if (key === last) return;
    last = key;
    const data = { ...tok, clientToken: clientToken || null, appVersion: appVersion || null };
    try {
      location.assign("https://sonora-bridge.invalid/token#" + encodeURIComponent(JSON.stringify(data)));
    } catch (_) {}
  };
  const send = (token, expiresAt, anonymous) => {
    if (!token) return;
    tok = { accessToken: token, expiresAt: expiresAt || 0, anonymous: !!anonymous };
    flush();
  };
  const report = (j) => {
    if (j && j.accessToken) send(j.accessToken, j.accessTokenExpirationTimestampMs, j.isAnonymous);
  };
  // Headers of the page's own API requests: the token (when seen only
  // there, assume the usual hour minus a margin) and the client token.
  const sawHeader = (name, value) => {
    const n = String(name).toLowerCase();
    const v = String(value || "");
    if (n === "authorization") {
      const m = /^Bearer\s+(\S+)/i.exec(v);
      if (m && (!tok || tok.accessToken !== m[1])) send(m[1], Date.now() + 50 * 60 * 1000, false);
    } else if (n === "client-token" && v) {
      clientToken = v;
      flush();
    } else if (n === "spotify-app-version" && v) {
      appVersion = v;
    }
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
      if (url && spotifyApi(url)) {
        // Headers named in the init win over the request's own; the
        // "authorization" one is seen last so the client token is known.
        const all = new Headers((input && input.headers) || {});
        new Headers((init && init.headers) || {}).forEach((v, k) => all.set(k, v));
        const auth = all.get("authorization");
        all.forEach((v, k) => { if (k !== "authorization") sawHeader(k, v); });
        if (auth) sawHeader("authorization", auth);
      }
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
    sawHeader(name, value);
    return setHeader.apply(this, arguments);
  };
})();"#;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reported {
    access_token: String,
    expires_at: i64,
    anonymous: bool,
    #[serde(default)]
    client_token: Option<String>,
    #[serde(default)]
    app_version: Option<String>,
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

    fn store(&self, mut token: Reported) {
        let mut current = self.current.lock().unwrap_or_else(|p| p.into_inner());
        // The client token outlives access tokens: keep the last one seen.
        if let Some(old) = &current.token {
            if token.client_token.is_none() {
                token.client_token = old.client_token.clone();
            }
            if token.app_version.is_none() {
                token.app_version = old.app_version.clone();
            }
        }
        current.token = Some(token);
        drop(current);
        self.arrived.notify_waiters();
    }

    fn snapshot(&self) -> Option<Reported> {
        self.current
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .token
            .clone()
    }

    /// Opens the hidden web player and waits for the token it gets.
    async fn fetch_token(self: &Arc<Self>) -> ProviderResult<Reported> {
        let _guard = self.opening.lock().await;
        if let Some(t) = self.valid().filter(|t| !t.anonymous) {
            return Ok(t);
        }
        // Keep the client token of an expired session.
        if let Some(t) = self
            .current
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .token
            .as_mut()
        {
            t.expires_at = 0;
        }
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
        let started = tokio::time::Instant::now();
        let deadline = started + TOKEN_TIMEOUT;
        let mut until = deadline;
        loop {
            let waiter = self.arrived.notified();
            tokio::pin!(waiter);
            waiter.as_mut().enable();
            if let Some(t) = self.snapshot().filter(|t| t.expires_at > now_ms()) {
                if t.anonymous || t.client_token.is_some() {
                    break;
                }
                // A token without its client token: give the page a moment
                // to make an API request that carries both.
                until = until.min(tokio::time::Instant::now() + CLIENT_TOKEN_WAIT);
            }
            if tokio::time::Instant::now() >= until {
                break;
            }
            let _ = tokio::time::timeout_at(until, waiter).await;
        }
        // The window is only needed to get the token.
        let _ = window.close();
        let Some(token) = self.snapshot().filter(|t| t.expires_at > now_ms()) else {
            return Err(ProviderError::Other(
                "the Spotify web player did not answer".into(),
            ));
        };
        tracing::info!(
            client_token = token.client_token.is_some(),
            ms = started.elapsed().as_millis() as u64,
            "Spotify web player token"
        );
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
            // An anonymous token may predate a sign-in: ask the page again.
            if !refresh
                && let Some(t) = self.0.valid()
                && !t.anonymous
            {
                return Ok(t.access_token);
            }
            if (refresh || self.0.valid().is_some_and(|t| t.anonymous))
                && let Some(t) = self
                    .0
                    .current
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .token
                    .as_mut()
            {
                // Expired, but its client token stays usable.
                t.expires_at = 0;
            }
            Ok(self.0.fetch_token().await?.access_token)
        })
    }

    fn headers(&self) -> Vec<(String, String)> {
        let mut out = vec![
            ("app-platform".to_owned(), "WebPlayer".to_owned()),
            ("accept".to_owned(), "application/json".to_owned()),
        ];
        if let Some(t) = self.0.snapshot() {
            if let Some(ct) = t.client_token {
                out.push(("client-token".to_owned(), ct));
            }
            if let Some(v) = t.app_version {
                out.push(("spotify-app-version".to_owned(), v));
            }
        }
        out
    }

    fn web_player(&self) -> bool {
        true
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
        assert_eq!(t.client_token, None);

        let data = r#"{"accessToken":"BQ","expiresAt":1,"anonymous":false,"clientToken":"AAC","appVersion":"1.2.3"}"#;
        let encoded: String = url::form_urlencoded::byte_serialize(data.as_bytes()).collect();
        let url: tauri::Url = format!("https://sonora-bridge.invalid/token#{encoded}")
            .parse()
            .unwrap();
        let t = bridge_payload(&url).unwrap();
        assert_eq!(t.client_token.as_deref(), Some("AAC"));
        assert_eq!(t.app_version.as_deref(), Some("1.2.3"));

        let other: tauri::Url = "https://open.spotify.com/#x".parse().unwrap();
        assert!(bridge_payload(&other).is_none());
        let wrong_path: tauri::Url = "https://sonora-bridge.invalid/other#x".parse().unwrap();
        assert!(bridge_payload(&wrong_path).is_none());
    }

    #[test]
    fn the_script_reports_through_the_bridge_host() {
        assert!(BRIDGE_JS.contains(BRIDGE_HOST));
        assert!(BRIDGE_JS.contains("accessTokenExpirationTimestampMs"));
        assert!(BRIDGE_JS.contains("client-token"));
    }
}
