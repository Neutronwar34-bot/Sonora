//! Scrobbling (docs/specs/integrations.md): Last.fm (desktop auth with the
//! user's API key and secret, MD5-signed calls) and ListenBrainz (user token).

use std::collections::BTreeMap;

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A listen as both services want it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listen {
    pub artist: String,
    pub track: String,
    pub album: Option<String>,
    pub duration_s: Option<u32>,
    /// When playback started (Unix seconds).
    pub started_at: i64,
    pub video_id: String,
}

/// Last.fm's rule: tracks longer than 30 s, played for half their length or
/// 4 minutes, whichever comes first.
pub fn should_scrobble(duration_ms: u64, played_ms: u64) -> bool {
    duration_ms > 30_000 && (played_ms * 2 >= duration_ms || played_ms >= 240_000)
}

/// Why a submission failed, which decides what happens to the queue.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SubmitError {
    /// Bad or revoked credentials: stop until the user reconnects.
    #[error("not authorized: {0}")]
    Auth(String),
    /// Network, rate limit or service down: keep and retry later.
    #[error("temporary: {0}")]
    Temporary(String),
    /// The service refused this data: drop it.
    #[error("rejected: {0}")]
    Rejected(String),
}

fn temporary(e: impl std::fmt::Display) -> SubmitError {
    SubmitError::Temporary(e.to_string())
}

// ---------------------------------------------------------------- Last.fm

const LASTFM_API: &str = "https://ws.audioscrobbler.com/2.0/";
/// `track.scrobble` accepts up to 50 listens per call.
pub const LASTFM_BATCH: usize = 50;

/// The user's API account (from last.fm/api/account/create).
#[derive(Debug, Clone)]
pub struct LastFmApp {
    pub api_key: String,
    pub secret: String,
}

/// `api_sig`: parameters sorted by name, `name` + `value` concatenated, the
/// secret appended, MD5 in hex. `format` and `callback` are not signed.
pub fn lastfm_signature(params: &BTreeMap<String, String>, secret: &str) -> String {
    let mut text = String::new();
    for (k, v) in params {
        if k != "format" && k != "callback" {
            text.push_str(k);
            text.push_str(v);
        }
    }
    text.push_str(secret);
    Md5::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Maps a Last.fm error code to what we should do.
pub fn lastfm_error(code: i64, message: &str) -> SubmitError {
    let m = format!("Last.fm {code}: {message}");
    match code {
        // Invalid session / API key, unauthorized token, suspended key.
        4 | 9 | 10 | 14 | 15 | 26 => SubmitError::Auth(m),
        // Operation failed, service offline, temporarily unavailable, rate limit.
        8 | 11 | 16 | 29 => SubmitError::Temporary(m),
        _ => SubmitError::Rejected(m),
    }
}

impl LastFmApp {
    async fn call(
        &self,
        http: &reqwest::Client,
        method: &str,
        mut params: BTreeMap<String, String>,
    ) -> Result<Value, SubmitError> {
        params.insert("method".into(), method.into());
        params.insert("api_key".into(), self.api_key.clone());
        let sig = lastfm_signature(&params, &self.secret);
        params.insert("api_sig".into(), sig);
        params.insert("format".into(), "json".into());
        let res = http
            .post(LASTFM_API)
            .form(&params)
            .send()
            .await
            .map_err(temporary)?;
        let status = res.status();
        let body: Value = res.json().await.map_err(temporary)?;
        if let Some(code) = body.get("error").and_then(Value::as_i64) {
            let msg = body.get("message").and_then(Value::as_str).unwrap_or("");
            return Err(lastfm_error(code, msg));
        }
        if !status.is_success() {
            return Err(temporary(format!("Last.fm HTTP {status}")));
        }
        Ok(body)
    }

    /// Step 1 of desktop auth: a token for the user to approve in the browser.
    pub async fn get_token(&self, http: &reqwest::Client) -> Result<String, SubmitError> {
        let body = self.call(http, "auth.getToken", BTreeMap::new()).await?;
        body.get("token")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| SubmitError::Rejected("Last.fm: no token".into()))
    }

    /// Where the user approves `token`.
    pub fn auth_url(&self, token: &str) -> String {
        format!(
            "https://www.last.fm/api/auth/?api_key={}&token={}",
            self.api_key, token
        )
    }

    /// Step 2: after approval, the session key (never expires) and user name.
    pub async fn get_session(
        &self,
        http: &reqwest::Client,
        token: &str,
    ) -> Result<(String, String), SubmitError> {
        let params = BTreeMap::from([("token".to_owned(), token.to_owned())]);
        let body = self.call(http, "auth.getSession", params).await?;
        let s = body
            .get("session")
            .ok_or_else(|| SubmitError::Rejected("Last.fm: no session".into()))?;
        let key = s.get("key").and_then(Value::as_str);
        let name = s.get("name").and_then(Value::as_str);
        match (key, name) {
            (Some(k), Some(n)) => Ok((k.to_owned(), n.to_owned())),
            _ => Err(SubmitError::Rejected("Last.fm: incomplete session".into())),
        }
    }

    pub async fn now_playing(
        &self,
        http: &reqwest::Client,
        session: &str,
        l: &Listen,
    ) -> Result<(), SubmitError> {
        let mut p = BTreeMap::from([
            ("sk".to_owned(), session.to_owned()),
            ("artist".to_owned(), l.artist.clone()),
            ("track".to_owned(), l.track.clone()),
        ]);
        if let Some(a) = &l.album {
            p.insert("album".into(), a.clone());
        }
        if let Some(d) = l.duration_s {
            p.insert("duration".into(), d.to_string());
        }
        self.call(http, "track.updateNowPlaying", p).await.map(drop)
    }

    /// Sends up to [`LASTFM_BATCH`] listens.
    pub async fn scrobble(
        &self,
        http: &reqwest::Client,
        session: &str,
        listens: &[Listen],
    ) -> Result<(), SubmitError> {
        self.call(
            http,
            "track.scrobble",
            lastfm_scrobble_params(session, listens),
        )
        .await
        .map(drop)
    }
}

/// `artist[i]`, `track[i]`, `timestamp[i]`… for a batch.
pub fn lastfm_scrobble_params(session: &str, listens: &[Listen]) -> BTreeMap<String, String> {
    let mut p = BTreeMap::from([("sk".to_owned(), session.to_owned())]);
    for (i, l) in listens.iter().take(LASTFM_BATCH).enumerate() {
        p.insert(format!("artist[{i}]"), l.artist.clone());
        p.insert(format!("track[{i}]"), l.track.clone());
        p.insert(format!("timestamp[{i}]"), l.started_at.to_string());
        if let Some(a) = &l.album {
            p.insert(format!("album[{i}]"), a.clone());
        }
        if let Some(d) = l.duration_s {
            p.insert(format!("duration[{i}]"), d.to_string());
        }
    }
    p
}

// ---------------------------------------------------------------- ListenBrainz

const LISTENBRAINZ_API: &str = "https://api.listenbrainz.org/1";
/// Listens per `import` submission.
pub const LISTENBRAINZ_BATCH: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListenKind {
    PlayingNow,
    Single,
    Import,
}

/// JSON body for `submit-listens`.
pub fn listenbrainz_payload(kind: ListenKind, listens: &[Listen], client_version: &str) -> Value {
    let items: Vec<Value> = listens
        .iter()
        .map(|l| {
            let mut info = json!({
                "media_player": "Sonora",
                "submission_client": "Sonora",
                "submission_client_version": client_version,
                "origin_url": format!("https://music.youtube.com/watch?v={}", l.video_id),
            });
            if let Some(d) = l.duration_s {
                info["duration_ms"] = json!(u64::from(d) * 1000);
            }
            let mut meta = json!({
                "artist_name": l.artist,
                "track_name": l.track,
                "additional_info": info,
            });
            if let Some(a) = &l.album {
                meta["release_name"] = json!(a);
            }
            let mut item = json!({ "track_metadata": meta });
            if kind != ListenKind::PlayingNow {
                item["listened_at"] = json!(l.started_at);
            }
            item
        })
        .collect();
    let listen_type = match kind {
        ListenKind::PlayingNow => "playing_now",
        ListenKind::Single => "single",
        ListenKind::Import => "import",
    };
    json!({ "listen_type": listen_type, "payload": items })
}

fn listenbrainz_status(status: reqwest::StatusCode, body: &str) -> SubmitError {
    let m = format!(
        "ListenBrainz HTTP {status}: {}",
        body.chars().take(200).collect::<String>()
    );
    match status.as_u16() {
        401 | 403 => SubmitError::Auth(m),
        429 | 500..=599 => SubmitError::Temporary(m),
        _ => SubmitError::Rejected(m),
    }
}

/// Checks a user token; returns the user name.
pub async fn listenbrainz_validate(
    http: &reqwest::Client,
    token: &str,
) -> Result<String, SubmitError> {
    let res = http
        .get(format!("{LISTENBRAINZ_API}/validate-token"))
        .header(reqwest::header::AUTHORIZATION, format!("Token {token}"))
        .send()
        .await
        .map_err(temporary)?;
    let status = res.status();
    let body: Value = res.json().await.map_err(temporary)?;
    if !status.is_success() {
        return Err(listenbrainz_status(status, &body.to_string()));
    }
    match (
        body.get("valid").and_then(Value::as_bool),
        body.get("user_name").and_then(Value::as_str),
    ) {
        (Some(true), Some(name)) => Ok(name.to_owned()),
        _ => Err(SubmitError::Auth("ListenBrainz: invalid token".into())),
    }
}

pub async fn listenbrainz_submit(
    http: &reqwest::Client,
    token: &str,
    kind: ListenKind,
    listens: &[Listen],
    client_version: &str,
) -> Result<(), SubmitError> {
    if listens.is_empty() {
        return Ok(());
    }
    let res = http
        .post(format!("{LISTENBRAINZ_API}/submit-listens"))
        .header(reqwest::header::AUTHORIZATION, format!("Token {token}"))
        .json(&listenbrainz_payload(kind, listens, client_version))
        .send()
        .await
        .map_err(temporary)?;
    let status = res.status();
    if status.is_success() {
        return Ok(());
    }
    let body = res.text().await.unwrap_or_default();
    Err(listenbrainz_status(status, &body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listen(i: i64) -> Listen {
        Listen {
            artist: "Björk".into(),
            track: format!("Jóga {i}"),
            album: Some("Homogenic".into()),
            duration_s: Some(305),
            started_at: 1_700_000_000 + i,
            video_id: "abcdefghijk".into(),
        }
    }

    #[test]
    fn scrobble_rule() {
        assert!(!should_scrobble(30_000, 30_000), "30 s tracks never count");
        assert!(should_scrobble(31_000, 15_500));
        assert!(!should_scrobble(200_000, 99_999));
        assert!(should_scrobble(200_000, 100_000));
        // Long tracks: 4 minutes are enough.
        assert!(should_scrobble(3_600_000, 240_000));
        assert!(!should_scrobble(3_600_000, 239_999));
        assert!(!should_scrobble(0, 500_000), "unknown length");
    }

    #[test]
    fn signature_matches_the_documented_scheme() {
        // md5("api_keyxxxmethodauth.getSessiontokenyyyzzz"), computed apart.
        let p = BTreeMap::from([
            ("method".to_owned(), "auth.getSession".to_owned()),
            ("token".to_owned(), "yyy".to_owned()),
            ("api_key".to_owned(), "xxx".to_owned()),
            ("format".to_owned(), "json".to_owned()),
        ]);
        assert_eq!(
            lastfm_signature(&p, "zzz"),
            "75df1fdb6b738160924a52b1732fdde7"
        );
        // UTF-8 values are signed as bytes.
        let p = BTreeMap::from([
            ("album".to_owned(), "Café".to_owned()),
            ("api_key".to_owned(), "k".to_owned()),
            ("artist".to_owned(), "Björk".to_owned()),
            ("method".to_owned(), "track.updateNowPlaying".to_owned()),
            ("sk".to_owned(), "s".to_owned()),
            ("track".to_owned(), "Jógas".to_owned()),
        ]);
        assert_eq!(lastfm_signature(&p, ""), "02c7a07828a7cbcc559540f2dc74572d");
    }

    #[test]
    fn batch_params_are_indexed_and_capped() {
        let many: Vec<Listen> = (0..60).map(listen).collect();
        let p = lastfm_scrobble_params("sk1", &many);
        assert_eq!(p["track[0]"], "Jóga 0");
        assert_eq!(p["timestamp[49]"], "1700000049");
        assert_eq!(p["duration[3]"], "305");
        assert!(!p.contains_key("track[50]"));
        assert_eq!(p["sk"], "sk1");
    }

    #[test]
    fn error_codes_decide_retry_or_reconnect() {
        assert!(matches!(lastfm_error(9, "x"), SubmitError::Auth(_)));
        assert!(matches!(lastfm_error(29, "x"), SubmitError::Temporary(_)));
        assert!(matches!(lastfm_error(6, "x"), SubmitError::Rejected(_)));
        let s = |c| listenbrainz_status(reqwest::StatusCode::from_u16(c).unwrap(), "");
        assert!(matches!(s(401), SubmitError::Auth(_)));
        assert!(matches!(s(429), SubmitError::Temporary(_)));
        assert!(matches!(s(503), SubmitError::Temporary(_)));
        assert!(matches!(s(400), SubmitError::Rejected(_)));
    }

    #[test]
    fn listenbrainz_payloads() {
        let now = listenbrainz_payload(ListenKind::PlayingNow, &[listen(1)], "0.1.0");
        assert_eq!(now["listen_type"], "playing_now");
        assert!(now["payload"][0].get("listened_at").is_none());
        let meta = &now["payload"][0]["track_metadata"];
        assert_eq!(meta["artist_name"], "Björk");
        assert_eq!(meta["release_name"], "Homogenic");
        assert_eq!(meta["additional_info"]["duration_ms"], 305_000);
        assert_eq!(
            meta["additional_info"]["origin_url"],
            "https://music.youtube.com/watch?v=abcdefghijk"
        );
        let batch = listenbrainz_payload(ListenKind::Import, &[listen(1), listen(2)], "0.1.0");
        assert_eq!(batch["listen_type"], "import");
        assert_eq!(batch["payload"][1]["listened_at"], 1_700_000_002);
    }
}
