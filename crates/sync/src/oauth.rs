//! OAuth 2.0 for desktop apps: authorization code with PKCE and a loopback
//! redirect (docs/specs/sync.md). Used by Spotify, later by the YouTube Data API.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::provider::{ProviderError, ProviderResult};

/// A PKCE pair: the secret verifier and the challenge sent with the authorization.
#[derive(Debug, Clone)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

impl Pkce {
    pub fn new() -> ProviderResult<Self> {
        Ok(Self::from_verifier(random_token(64)?))
    }

    /// S256 challenge for a given verifier.
    pub fn from_verifier(verifier: String) -> Self {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        Self {
            verifier,
            challenge,
        }
    }
}

/// URL-safe random text from `bytes` random bytes (verifiers, `state`).
pub fn random_token(bytes: usize) -> ProviderResult<String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf)
        .map_err(|e| ProviderError::Other(format!("no system randomness: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(buf))
}

/// Tokens as stored (in the OS keychain, never in the database).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    /// Unix seconds when the access token stops working.
    pub expires_at: i64,
}

impl Tokens {
    /// True when the access token expires within a minute.
    pub fn stale(&self, now: i64) -> bool {
        now + 60 >= self.expires_at
    }
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: i64,
}

fn now() -> i64 {
    sonora_common::cache::unix_now()
}

/// Reads a token endpoint answer. A refresh may omit the refresh token:
/// then the previous one stays valid.
pub fn parse_token_answer(
    body: &str,
    previous_refresh: Option<&str>,
    now: i64,
) -> ProviderResult<Tokens> {
    let a: TokenAnswer = serde_json::from_str(body)
        .map_err(|e| ProviderError::Other(format!("token answer: {e}")))?;
    Ok(Tokens {
        access_token: a.access_token,
        refresh_token: a
            .refresh_token
            .or_else(|| previous_refresh.map(str::to_owned)),
        expires_at: now + a.expires_in,
    })
}

async fn post_form(
    http: &reqwest::Client,
    token_url: &str,
    form: &[(&str, &str)],
    previous_refresh: Option<&str>,
) -> ProviderResult<Tokens> {
    let res = http
        .post(token_url)
        .form(form)
        .send()
        .await
        .map_err(|e| ProviderError::Other(e.to_string()))?;
    let status = res.status();
    let body = res
        .text()
        .await
        .map_err(|e| ProviderError::Other(e.to_string()))?;
    if status.as_u16() == 400 || status.as_u16() == 401 {
        // invalid_grant: the refresh token was revoked or expired.
        return Err(ProviderError::NotSignedIn);
    }
    if !status.is_success() {
        return Err(ProviderError::Other(format!(
            "token endpoint HTTP {status}"
        )));
    }
    parse_token_answer(&body, previous_refresh, now())
}

/// Trades the authorization code for tokens.
/// The app's credentials at a token endpoint. Google wants the secret even
/// for desktop apps (where it is not really secret); Spotify with PKCE does not.
#[derive(Debug, Clone, Copy)]
pub struct Client<'a> {
    pub token_url: &'a str,
    pub id: &'a str,
    pub secret: Option<&'a str>,
}

impl<'a> Client<'a> {
    fn form<'b>(&self, mut form: Vec<(&'b str, &'b str)>) -> Vec<(&'b str, &'b str)>
    where
        'a: 'b,
    {
        form.push(("client_id", self.id));
        if let Some(secret) = self.secret {
            form.push(("client_secret", secret));
        }
        form
    }
}

pub async fn exchange_code(
    http: &reqwest::Client,
    client: Client<'_>,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> ProviderResult<Tokens> {
    let form = client.form(vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("code_verifier", verifier),
    ]);
    post_form(http, client.token_url, &form, None).await
}

/// Gets a new access token with the refresh token.
pub async fn refresh(
    http: &reqwest::Client,
    client: Client<'_>,
    refresh_token: &str,
) -> ProviderResult<Tokens> {
    let form = client.form(vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
    ]);
    post_form(http, client.token_url, &form, Some(refresh_token)).await
}

/// Page shown in the browser once the code arrived.
const DONE_PAGE: &str = "<!doctype html><meta charset=utf-8><title>Sonora</title>\
<body style=\"font:16px system-ui;padding:3em\"><h1>Listo</h1>\
<p>Ya puedes cerrar esta pestaña y volver a Sonora. / You can close this tab.</p>";

/// Value of `key` in a query string (percent-decoded).
fn query_value(query: &str, key: &str) -> Option<String> {
    url::form_urlencoded::parse(query.as_bytes())
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

/// Waits on the loopback listener for the redirect to `path` and returns the
/// authorization code. Checks `state`; an `error` parameter (the user said
/// no) ends the wait.
pub async fn wait_for_code(
    listener: TcpListener,
    path: &str,
    expected_state: &str,
    timeout: Duration,
) -> ProviderResult<String> {
    let wait = async {
        loop {
            let (mut stream, _) = listener
                .accept()
                .await
                .map_err(|e| ProviderError::Other(e.to_string()))?;
            let mut buf = vec![0u8; 8192];
            let n = stream.read(&mut buf).await.unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]);
            let target = request
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("");
            let (req_path, query) = target.split_once('?').unwrap_or((target, ""));
            if req_path != path {
                let _ = stream
                    .write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .await;
                continue;
            }
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{DONE_PAGE}",
                DONE_PAGE.len()
            );
            let _ = stream.write_all(reply.as_bytes()).await;
            if let Some(err) = query_value(query, "error") {
                return Err(ProviderError::Forbidden(err));
            }
            if query_value(query, "state").as_deref() != Some(expected_state) {
                return Err(ProviderError::Other("OAuth state mismatch".into()));
            }
            return query_value(query, "code")
                .ok_or_else(|| ProviderError::Other("no authorization code".into()));
        }
    };
    tokio::time::timeout(timeout, wait)
        .await
        .map_err(|_| ProviderError::Other("sign-in timed out".into()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_is_s256_of_the_verifier() {
        // Expected value computed independently (Python hashlib + urlsafe base64).
        let p = Pkce::from_verifier("dBjftJeZ4CVP-mJ92K9oxbeBFJb1H8oGFs1j3gCKiWI".into());
        assert_eq!(p.challenge, "b_G0u-pZH99DoiL4AlZN1nnPe63Cq7BGGyTY9vxyXiQ");
        let fresh = Pkce::new().unwrap();
        assert!((43..=128).contains(&fresh.verifier.len()));
        assert_ne!(Pkce::new().unwrap().verifier, fresh.verifier);
    }

    #[test]
    fn token_answers_keep_the_old_refresh_token() {
        let first = parse_token_answer(
            r#"{"access_token":"a1","token_type":"Bearer","expires_in":3600,"refresh_token":"r1"}"#,
            None,
            1_000,
        )
        .unwrap();
        assert_eq!(first.refresh_token.as_deref(), Some("r1"));
        assert_eq!(first.expires_at, 4_600);
        let refreshed = parse_token_answer(
            r#"{"access_token":"a2","expires_in":3600}"#,
            Some("r1"),
            2_000,
        )
        .unwrap();
        assert_eq!(refreshed.refresh_token.as_deref(), Some("r1"));
        assert!(!refreshed.stale(2_000));
        assert!(refreshed.stale(5_550));
    }

    async fn call(port: u16, target: &str) -> String {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        s.write_all(format!("GET {target} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).await.unwrap();
        out
    }

    #[tokio::test]
    async fn loopback_returns_the_code_after_other_requests() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let waiter = tokio::spawn(wait_for_code(
            listener,
            "/callback",
            "st",
            Duration::from_secs(5),
        ));
        // Browsers ask for a favicon too.
        assert!(call(port, "/favicon.ico").await.contains("404"));
        let page = call(port, "/callback?code=abc%2F1&state=st").await;
        assert!(page.contains("200 OK"));
        assert_eq!(waiter.await.unwrap().unwrap(), "abc/1");
    }

    #[tokio::test]
    async fn loopback_rejects_a_wrong_state_or_a_refusal() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let waiter = tokio::spawn(wait_for_code(
            listener,
            "/callback",
            "st",
            Duration::from_secs(5),
        ));
        call(port, "/callback?error=access_denied&state=st").await;
        assert!(matches!(
            waiter.await.unwrap(),
            Err(ProviderError::Forbidden(_))
        ));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let waiter = tokio::spawn(wait_for_code(
            listener,
            "/callback",
            "st",
            Duration::from_secs(5),
        ));
        call(port, "/callback?code=x&state=other").await;
        assert!(waiter.await.unwrap().is_err());
    }
}
