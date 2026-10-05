//! Sonora's cloud (docs/specs/cloud.md): a small Supabase client for Auth
//! (GoTrue) and the database (PostgREST and RPC). Only the project URL and
//! the publishable key are used; row level security decides what each
//! account can read and write.

use std::sync::{Arc, Mutex};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Rows asked per request when reading a table.
const SELECT_PAGE: usize = 1000;

/// A token is renewed when it has less than this left (seconds).
const REFRESH_MARGIN: i64 = 60;

#[derive(Debug, thiserror::Error)]
pub enum CloudError {
    #[error("not signed in to the Sonora cloud")]
    NotSignedIn,
    /// Wrong email or password, or an expired session.
    #[error("{0}")]
    Auth(String),
    #[error("the email address has not been confirmed yet")]
    EmailNotConfirmed,
    #[error("network: {0}")]
    Http(String),
    #[error("cloud error {status}: {message}")]
    Api { status: u16, message: String },
}

pub type Result<T> = std::result::Result<T, CloudError>;

fn http_err(e: impl std::fmt::Display) -> CloudError {
    CloudError::Http(e.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudConfig {
    /// `https://<project>.supabase.co`
    pub url: String,
    /// Publishable (or legacy anon) key.
    pub key: String,
}

/// A signed-in session (kept in the OS keychain by the app).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub access_token: String,
    pub refresh_token: String,
    /// Unix seconds.
    pub expires_at: i64,
    pub user_id: String,
    pub email: Option<String>,
}

impl Session {
    pub fn stale(&self, now: i64) -> bool {
        self.expires_at - now < REFRESH_MARGIN
    }
}

/// Outcome of creating an account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignUp {
    SignedIn(Session),
    /// The project asks to confirm the email before signing in.
    ConfirmEmail,
}

/// Called with every new session (or `None` after signing out).
pub type SessionSink = Arc<dyn Fn(Option<&Session>) + Send + Sync>;

pub struct Cloud {
    http: reqwest::Client,
    config: CloudConfig,
    session: Mutex<Option<Session>>,
    refreshing: tokio::sync::Mutex<()>,
    on_session: SessionSink,
}

/// Reads a GoTrue token answer.
pub fn parse_session(body: &Value, now: i64) -> Option<Session> {
    let access_token = body["access_token"].as_str()?.to_owned();
    let refresh_token = body["refresh_token"].as_str()?.to_owned();
    let expires_at = body["expires_at"]
        .as_i64()
        .or_else(|| body["expires_in"].as_i64().map(|s| now + s))
        .unwrap_or(now + 3600);
    Some(Session {
        access_token,
        refresh_token,
        expires_at,
        user_id: body["user"]["id"].as_str()?.to_owned(),
        email: body["user"]["email"].as_str().map(str::to_owned),
    })
}

/// A readable message from a GoTrue or PostgREST error body.
pub fn error_message(body: &Value) -> String {
    ["msg", "message", "error_description", "error"]
        .iter()
        .find_map(|k| body[*k].as_str())
        .unwrap_or("unknown error")
        .to_owned()
}

fn auth_error(status: u16, body: &Value) -> CloudError {
    let code = body["error_code"].as_str().unwrap_or_default();
    if code == "email_not_confirmed" {
        return CloudError::EmailNotConfirmed;
    }
    let message = error_message(body);
    if status == 400 || status == 401 || status == 422 {
        CloudError::Auth(message)
    } else {
        CloudError::Api { status, message }
    }
}

fn now() -> i64 {
    sonora_common::cache::unix_now()
}

impl Cloud {
    pub fn new(
        http: reqwest::Client,
        config: CloudConfig,
        session: Option<Session>,
        on_session: SessionSink,
    ) -> Self {
        Self {
            http,
            config,
            session: Mutex::new(session),
            refreshing: tokio::sync::Mutex::new(()),
            on_session,
        }
    }

    fn current(&self) -> Option<Session> {
        self.session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn set(&self, session: Option<Session>) {
        (self.on_session)(session.as_ref());
        *self
            .session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = session;
    }

    pub fn user_id(&self) -> Option<String> {
        self.current().map(|s| s.user_id)
    }

    pub fn email(&self) -> Option<String> {
        self.current().and_then(|s| s.email)
    }

    pub fn signed_in(&self) -> bool {
        self.current().is_some()
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{}", self.config.url.trim_end_matches('/'), path)
    }

    async fn auth_post(&self, path: &str, body: &Value, bearer: Option<&str>) -> Result<Value> {
        let mut req = self
            .http
            .post(self.url(path))
            .header("apikey", &self.config.key)
            .json(body);
        if let Some(token) = bearer {
            req = req.bearer_auth(token);
        }
        let res = req.send().await.map_err(http_err)?;
        let status = res.status().as_u16();
        let text = res.text().await.map_err(http_err)?;
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if (200..300).contains(&status) {
            Ok(value)
        } else {
            Err(auth_error(status, &value))
        }
    }

    /// Creates an account. `display_name` goes to the public profile.
    pub async fn sign_up(&self, email: &str, password: &str, display_name: &str) -> Result<SignUp> {
        let body = json!({
            "email": email.trim(),
            "password": password,
            "data": { "display_name": display_name.trim() },
        });
        let answer = self.auth_post("auth/v1/signup", &body, None).await?;
        match parse_session(&answer, now()) {
            Some(s) => {
                self.set(Some(s.clone()));
                Ok(SignUp::SignedIn(s))
            }
            None => Ok(SignUp::ConfirmEmail),
        }
    }

    pub async fn sign_in(&self, email: &str, password: &str) -> Result<Session> {
        let body = json!({ "email": email.trim(), "password": password });
        let answer = self
            .auth_post("auth/v1/token?grant_type=password", &body, None)
            .await?;
        let s = parse_session(&answer, now())
            .ok_or_else(|| CloudError::Auth("unexpected sign-in answer".into()))?;
        self.set(Some(s.clone()));
        Ok(s)
    }

    pub async fn sign_out(&self) {
        if let Some(s) = self.current() {
            let _ = self
                .auth_post("auth/v1/logout", &json!({}), Some(&s.access_token))
                .await;
        }
        self.set(None);
    }

    async fn refresh(&self) -> Result<String> {
        let _guard = self.refreshing.lock().await;
        let s = self.current().ok_or(CloudError::NotSignedIn)?;
        if !s.stale(now()) {
            // Another caller refreshed it while we waited.
            return Ok(s.access_token);
        }
        let body = json!({ "refresh_token": s.refresh_token });
        match self
            .auth_post("auth/v1/token?grant_type=refresh_token", &body, None)
            .await
        {
            Ok(answer) => {
                let fresh = parse_session(&answer, now())
                    .ok_or_else(|| CloudError::Auth("unexpected refresh answer".into()))?;
                let token = fresh.access_token.clone();
                self.set(Some(fresh));
                Ok(token)
            }
            Err(CloudError::Auth(m)) => {
                // The refresh token was revoked: the user must sign in again.
                self.set(None);
                Err(CloudError::Auth(m))
            }
            Err(e) => Err(e),
        }
    }

    /// A valid access token, renewed if needed.
    pub async fn token(&self) -> Result<String> {
        let s = self.current().ok_or(CloudError::NotSignedIn)?;
        if s.stale(now()) {
            self.refresh().await
        } else {
            Ok(s.access_token)
        }
    }

    async fn rest(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&Value>,
        prefer: Option<&str>,
    ) -> Result<Value> {
        let mut token = self.token().await?;
        for attempt in 0..2 {
            let mut req = self
                .http
                .request(method.clone(), self.url(path))
                .header("apikey", &self.config.key)
                .bearer_auth(&token);
            if let Some(p) = prefer {
                req = req.header("Prefer", p);
            }
            if let Some(b) = body {
                req = req.json(b);
            }
            let res = req.send().await.map_err(http_err)?;
            let status = res.status().as_u16();
            if status == 401 && attempt == 0 {
                // Force a renewal once (clock skew or revoked token).
                if let Ok(mut guard) = self.session.lock()
                    && let Some(s) = guard.as_mut()
                {
                    s.expires_at = 0;
                }
                token = self.refresh().await?;
                continue;
            }
            let text = res.text().await.map_err(http_err)?;
            let value: Value = if text.trim().is_empty() {
                Value::Null
            } else {
                serde_json::from_str(&text).unwrap_or(Value::Null)
            };
            if (200..300).contains(&status) {
                return Ok(value);
            }
            return Err(CloudError::Api {
                status,
                message: error_message(&value),
            });
        }
        Err(CloudError::NotSignedIn)
    }

    /// `GET /rest/v1/<table>?<query>` (PostgREST filters and `select`).
    ///
    /// Reads every row, page by page: the server stops at 1000 rows per
    /// request, and a cut list looks like deletions to the sync. A query
    /// with its own `limit=` gets a single request. Queries that can pass
    /// 1000 rows must carry an `order=` on a unique key, so the pages don't
    /// skip or repeat rows when the table changes meanwhile.
    pub async fn select<T: DeserializeOwned>(&self, table: &str, query: &str) -> Result<Vec<T>> {
        let rows = |v: Value| -> Result<Vec<Value>> {
            match v {
                Value::Array(a) => Ok(a),
                Value::Null => Ok(Vec::new()),
                other => Err(CloudError::Http(format!("unexpected rows: {other}"))),
            }
        };
        let parse = |all: Vec<Value>| {
            serde_json::from_value(Value::Array(all))
                .map_err(|e| CloudError::Http(format!("unexpected rows: {e}")))
        };
        if query.split('&').any(|p| p.starts_with("limit=")) {
            let v = self
                .rest(
                    reqwest::Method::GET,
                    &format!("rest/v1/{table}?{query}"),
                    None,
                    None,
                )
                .await?;
            return parse(rows(v)?);
        }
        let mut all = Vec::new();
        loop {
            let v = self
                .rest(
                    reqwest::Method::GET,
                    &format!(
                        "rest/v1/{table}?{query}&limit={SELECT_PAGE}&offset={}",
                        all.len()
                    ),
                    None,
                    None,
                )
                .await?;
            let page = rows(v)?;
            let n = page.len();
            all.extend(page);
            // A short page is the last one (Supabase caps pages at 1000).
            if n < SELECT_PAGE {
                break;
            }
        }
        parse(all)
    }

    /// Inserts or updates rows (`on_conflict` columns) and returns them.
    pub async fn upsert(&self, table: &str, rows: &Value, on_conflict: &str) -> Result<Value> {
        let path = if on_conflict.is_empty() {
            format!("rest/v1/{table}")
        } else {
            format!("rest/v1/{table}?on_conflict={on_conflict}")
        };
        self.rest(
            reqwest::Method::POST,
            &path,
            Some(rows),
            Some("resolution=merge-duplicates,return=representation"),
        )
        .await
    }

    /// Inserts rows and returns them.
    /// `POST` rows. Nothing is read back: returning the new row also needs the
    /// table's read policy to accept it, so callers choose ids themselves.
    pub async fn insert(&self, table: &str, rows: &Value) -> Result<()> {
        self.rest(
            reqwest::Method::POST,
            &format!("rest/v1/{table}"),
            Some(rows),
            Some("return=minimal"),
        )
        .await
        .map(drop)
    }

    /// `PATCH` rows matching `filter` (e.g. `id=eq.<uuid>`).
    pub async fn update(&self, table: &str, filter: &str, patch: &Value) -> Result<()> {
        self.rest(
            reqwest::Method::PATCH,
            &format!("rest/v1/{table}?{filter}"),
            Some(patch),
            Some("return=minimal"),
        )
        .await
        .map(drop)
    }

    /// Deletes rows matching `filter`.
    pub async fn delete(&self, table: &str, filter: &str) -> Result<()> {
        self.rest(
            reqwest::Method::DELETE,
            &format!("rest/v1/{table}?{filter}"),
            None,
            Some("return=minimal"),
        )
        .await
        .map(drop)
    }

    /// Calls a database function.
    pub async fn rpc(&self, name: &str, args: &Value) -> Result<Value> {
        self.rest(
            reqwest::Method::POST,
            &format!("rest/v1/rpc/{name}"),
            Some(args),
            None,
        )
        .await
    }
}

/// Percent-encodes a query value (spaces as `%20`, never `+`).
pub fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A PostgREST `eq` filter value.
pub fn eq(value: &str) -> String {
    format!("eq.{}", encode(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_are_read_from_token_answers() {
        let body = json!({
            "access_token": "jwt", "token_type": "bearer", "expires_in": 3600,
            "expires_at": 1_790_000_000, "refresh_token": "r1",
            "user": {"id": "u-1", "email": "a@b.c"}
        });
        let s = parse_session(&body, 0).unwrap();
        assert_eq!(s.user_id, "u-1");
        assert_eq!(s.expires_at, 1_790_000_000);
        assert_eq!(s.email.as_deref(), Some("a@b.c"));
        // Without expires_at the lifetime counts from now.
        let mut b = body.clone();
        b["expires_at"] = Value::Null;
        assert_eq!(parse_session(&b, 100).unwrap().expires_at, 3700);
        // A sign-up waiting for email confirmation has no tokens.
        assert!(parse_session(&json!({"id": "u-2", "email": "x@y.z"}), 0).is_none());
    }

    #[test]
    fn stale_sessions_are_renewed_before_they_expire() {
        let s = Session {
            access_token: "a".into(),
            refresh_token: "r".into(),
            expires_at: 1000,
            user_id: "u".into(),
            email: None,
        };
        assert!(!s.stale(900));
        assert!(s.stale(950));
    }

    #[test]
    fn errors_are_explained() {
        let bad = json!({"code": 400, "error_code": "invalid_credentials", "msg": "Invalid login credentials"});
        assert!(
            matches!(auth_error(400, &bad), CloudError::Auth(m) if m == "Invalid login credentials")
        );
        let unconfirmed =
            json!({"error_code": "email_not_confirmed", "msg": "Email not confirmed"});
        assert!(matches!(
            auth_error(400, &unconfirmed),
            CloudError::EmailNotConfirmed
        ));
        let rest = json!({"code": "42501", "message": "permission denied"});
        assert_eq!(error_message(&rest), "permission denied");
        assert!(matches!(
            auth_error(500, &rest),
            CloudError::Api { status: 500, .. }
        ));
    }

    #[test]
    fn filter_values_are_encoded() {
        assert_eq!(eq("a b&c"), "eq.a%20b%26c");
    }
}
