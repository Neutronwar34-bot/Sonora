//! Innertube transport: POST JSON with the WEB_REMIX context, visitor id reuse,
//! retries with exponential backoff on network errors and 5xx, and `Retry-After`
//! handling on 429. Other 4xx responses are returned immediately.

use std::sync::RwLock;
use std::time::Duration;

use reqwest::StatusCode;
use serde_json::{Value, json};

use crate::config::MusicClient;
use crate::{Error, Result, nav_str};

const MAX_RETRIES: u32 = 2;
const BASE_BACKOFF: Duration = Duration::from_millis(300);
const MAX_RETRY_AFTER: Duration = Duration::from_secs(10);

/// Interface language (`hl`) and region (`gl`) sent with every request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locale {
    pub hl: String,
    pub gl: String,
}

impl Default for Locale {
    fn default() -> Self {
        Self {
            hl: "es".into(),
            gl: "ES".into(),
        }
    }
}

pub struct InnertubeClient {
    http: reqwest::Client,
    client: MusicClient,
    locale: RwLock<Locale>,
    visitor_id: RwLock<Option<String>>,
}

impl InnertubeClient {
    pub fn new(http: reqwest::Client, client: MusicClient, locale: Locale) -> Self {
        Self {
            http,
            client,
            locale: RwLock::new(locale),
            visitor_id: RwLock::new(None),
        }
    }

    pub fn set_locale(&self, locale: Locale) {
        if let Ok(mut l) = self.locale.write() {
            *l = locale;
        }
    }

    pub fn locale(&self) -> Locale {
        self.locale.read().map(|l| l.clone()).unwrap_or_default()
    }

    pub fn visitor_id(&self) -> Option<String> {
        self.visitor_id.read().ok().and_then(|v| v.clone())
    }

    fn context(&self) -> Value {
        let locale = self.locale();
        json!({
            "client": {
                "clientName": self.client.client_name,
                "clientVersion": self.client.client_version,
                "hl": locale.hl,
                "gl": locale.gl,
            },
            "user": {}
        })
    }

    /// POSTs `body` (plus the client context) to `endpoint`. `query` is appended
    /// to the URL (e.g. `&ctoken=...&continuation=...&type=next`).
    pub async fn post(&self, endpoint: &str, mut body: Value, query: &str) -> Result<Value> {
        if let Value::Object(map) = &mut body {
            map.insert("context".into(), self.context());
        }
        let url = format!(
            "{}{}?prettyPrint=false{}",
            self.client.api_base, endpoint, query
        );

        let mut attempt = 0;
        loop {
            let mut req = self
                .http
                .post(&url)
                .header("Content-Type", "application/json")
                .header("Origin", "https://music.youtube.com")
                .header("Referer", "https://music.youtube.com/")
                .header("User-Agent", &self.client.user_agent)
                .header("X-Youtube-Client-Name", "67")
                .header("X-Youtube-Client-Version", &self.client.client_version)
                .json(&body);
            if let Some(v) = self.visitor_id() {
                req = req.header("X-Goog-Visitor-Id", v);
            }

            let wait = match req.send().await {
                Ok(res) if res.status().is_success() => {
                    let json: Value = res.json().await?;
                    self.remember_visitor(&json);
                    return Ok(json);
                }
                Ok(res) if res.status() == StatusCode::TOO_MANY_REQUESTS => res
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
                    .map_or(BASE_BACKOFF * 2u32.pow(attempt), Duration::from_secs)
                    .min(MAX_RETRY_AFTER),
                Ok(res) if res.status().is_server_error() => BASE_BACKOFF * 2u32.pow(attempt),
                Ok(res) => return Err(Error::Status(res.status().as_u16())),
                Err(e) if e.is_timeout() || e.is_connect() || e.is_request() => {
                    if attempt >= MAX_RETRIES {
                        return Err(e.into());
                    }
                    BASE_BACKOFF * 2u32.pow(attempt)
                }
                Err(e) => return Err(e.into()),
            };
            if attempt >= MAX_RETRIES {
                return Err(Error::Exhausted);
            }
            attempt += 1;
            tracing::debug!(endpoint, attempt, ?wait, "retrying innertube request");
            tokio::time::sleep(wait).await;
        }
    }

    fn remember_visitor(&self, json: &Value) {
        if self.visitor_id().is_some() {
            return;
        }
        if let Some(v) = nav_str!(json, "responseContext", "visitorData")
            && let Ok(mut slot) = self.visitor_id.write()
        {
            *slot = Some(v.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// Minimal HTTP server answering with `responses` in order.
    async fn serve(responses: Vec<(u16, &'static str)>) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            for (status, body) in responses {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = vec![0u8; 64 * 1024];
                let _ = sock.read(&mut buf).await;
                counter.fetch_add(1, Ordering::SeqCst);
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(reply.as_bytes()).await;
            }
        });
        (format!("http://{addr}/"), hits)
    }

    fn client(base: String) -> InnertubeClient {
        let mut cfg = crate::config::ClientsFile::bundled().unwrap().music;
        cfg.api_base = base;
        InnertubeClient::new(reqwest::Client::new(), cfg, Locale::default())
    }

    #[tokio::test]
    async fn retries_server_errors_and_keeps_visitor_id() {
        let ok = r#"{"responseContext":{"visitorData":"VIS123"},"ok":true}"#;
        let (base, hits) = serve(vec![(503, "{}"), (200, ok)]).await;
        let c = client(base);
        let res = c.post("search", json!({"query": "x"}), "").await.unwrap();
        assert_eq!(res["ok"], true);
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        assert_eq!(c.visitor_id().as_deref(), Some("VIS123"));
    }

    #[tokio::test]
    async fn does_not_retry_client_errors() {
        let (base, hits) = serve(vec![(400, "{}"), (200, "{}")]).await;
        let err = client(base)
            .post("search", json!({}), "")
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Status(400)));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn gives_up_after_max_retries() {
        let (base, hits) = serve(vec![(500, "{}"), (500, "{}"), (500, "{}")]).await;
        let err = client(base)
            .post("search", json!({}), "")
            .await
            .unwrap_err();
        assert!(matches!(err, Error::Exhausted));
        assert_eq!(hits.load(Ordering::SeqCst), 3);
    }
}
