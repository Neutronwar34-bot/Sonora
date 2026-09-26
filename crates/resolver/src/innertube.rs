//! Fast path: Innertube `player` with clients that return direct URLs.

use serde::Deserialize;
use serde_json::{Value, json};
use sonora_common::stream::{Codec, ResolveRoute, ResolvedStream};

use crate::AudioPrefs;

/// One player client from `resources/innertube-clients.json` (`player` array).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerClient {
    /// Short id used for health tracking and diagnostics ("visionos").
    pub name: String,
    pub host: String,
    pub client_name: String,
    pub client_version: String,
    /// Numeric id for `X-YouTube-Client-Name`.
    pub client_name_id: u32,
    pub user_agent: String,
    /// Extra `context.client` fields (device model, OS...).
    #[serde(default)]
    pub context: serde_json::Map<String, Value>,
}

impl PlayerClient {
    pub fn player_url(&self) -> String {
        format!("https://{}/youtubei/v1/player?prettyPrint=false", self.host)
    }

    pub fn visitor_url(&self) -> String {
        format!(
            "https://{}/youtubei/v1/visitor_id?prettyPrint=false",
            self.host
        )
    }

    pub fn context(&self, visitor: Option<&str>, hl: &str, gl: &str) -> Value {
        let mut client = self.context.clone();
        client.insert("clientName".into(), json!(self.client_name));
        client.insert("clientVersion".into(), json!(self.client_version));
        client.insert("hl".into(), json!(hl));
        client.insert("gl".into(), json!(gl));
        if let Some(v) = visitor {
            client.insert("visitorData".into(), json!(v));
        }
        json!({ "client": client })
    }

    pub fn player_body(&self, video_id: &str, visitor: Option<&str>, hl: &str, gl: &str) -> Value {
        json!({
            "context": self.context(visitor, hl, gl),
            "videoId": video_id,
            "contentCheckOk": true,
            "racyCheckOk": true,
            "playbackContext": { "contentPlaybackContext": { "html5Preference": "HTML5_PREF_WANTS" } },
        })
    }
}

/// Why a `player` response couldn't give a stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerFailure {
    /// The client is being refused (bot check, PO token, signature cipher):
    /// count it against the client and try the next route.
    Client(String),
    /// The video doesn't exist or was removed: no route will help.
    Video(String),
    /// Could be the client or the video (UNPLAYABLE, age/content checks): try the
    /// next route without counting it against this client's health.
    Ambiguous(String),
}

/// Unix seconds from the `expire` query parameter of a googlevideo URL.
pub fn url_expiry(url: &str) -> Option<i64> {
    let query = url.split_once('?')?.1;
    query
        .split('&')
        .find_map(|kv| kv.strip_prefix("expire="))
        .and_then(|v| v.parse().ok())
}

fn codec_of(mime: &str) -> Codec {
    if mime.contains("opus") {
        Codec::Opus
    } else if mime.contains("mp4a") {
        Codec::Aac
    } else {
        Codec::Other
    }
}

/// Itag preference: F1 AAC (140 → 141); with `prefer_opus`, 251 → 141 → 140;
/// data saver: 139 (AAC 48 kbps) → 140.
pub fn itag_order(prefs: &AudioPrefs) -> &'static [u64] {
    if prefs.low_bitrate {
        &[139, 140]
    } else if prefs.prefer_opus {
        &[251, 141, 140]
    } else {
        &[140, 141]
    }
}

/// Parses a `player` response into a stream for `prefs`.
pub fn parse_player(
    json: &Value,
    prefs: &AudioPrefs,
    client: &PlayerClient,
    now: i64,
) -> Result<ResolvedStream, PlayerFailure> {
    let status = json
        .pointer("/playabilityStatus/status")
        .and_then(Value::as_str)
        .unwrap_or("");
    let reason = json
        .pointer("/playabilityStatus/reason")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    match status {
        "OK" => {}
        // Bot checks depend on the client/session: another route may work.
        "LOGIN_REQUIRED" | "" => return Err(PlayerFailure::Client(format!("{status}: {reason}"))),
        "ERROR" => return Err(PlayerFailure::Video(format!("{status}: {reason}"))),
        _ => return Err(PlayerFailure::Ambiguous(format!("{status}: {reason}"))),
    }
    let formats = json
        .pointer("/streamingData/adaptiveFormats")
        .and_then(Value::as_array)
        .ok_or_else(|| PlayerFailure::Client("no adaptiveFormats".into()))?;

    let chosen = itag_order(prefs)
        .iter()
        .find_map(|itag| {
            formats
                .iter()
                .find(|f| f.get("itag").and_then(Value::as_u64) == Some(*itag))
        })
        .ok_or_else(|| PlayerFailure::Client("no preferred audio format".into()))?;
    let Some(url) = chosen.get("url").and_then(Value::as_str) else {
        let why = if chosen.get("signatureCipher").is_some() {
            "signatureCipher"
        } else {
            "no url"
        };
        return Err(PlayerFailure::Client(why.into()));
    };

    let mime = chosen
        .get("mimeType")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let expires_at = url_expiry(url).or_else(|| {
        json.pointer("/streamingData/expiresInSeconds")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<i64>().ok())
            .map(|s| now + s)
    });
    Ok(ResolvedStream {
        url: url.to_owned(),
        headers: vec![("User-Agent".into(), client.user_agent.clone())],
        codec: codec_of(&mime),
        mime,
        itag: chosen.get("itag").and_then(Value::as_u64).map(|i| i as u32),
        bitrate: chosen.get("bitrate").and_then(Value::as_u64).unwrap_or(0) as u32,
        content_length: chosen
            .get("contentLength")
            .and_then(Value::as_str)
            .and_then(|s| s.parse().ok()),
        duration_ms: chosen
            .get("approxDurationMs")
            .and_then(Value::as_str)
            .and_then(|s| s.parse().ok()),
        loudness_db: json
            .pointer("/playerConfig/audioConfig/loudnessDb")
            .or_else(|| json.pointer("/playerConfig/audioConfig/perceptualLoudnessDb"))
            .and_then(Value::as_f64)
            .map(|v| v as f32),
        expires_at: expires_at.unwrap_or(now + 6 * 3600),
        via: ResolveRoute::Innertube(client.name.clone()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiry_from_url() {
        let url = "https://rr1.googlevideo.com/videoplayback?expire=1790000000&ei=x&itag=140";
        assert_eq!(url_expiry(url), Some(1_790_000_000));
        assert_eq!(url_expiry("https://x/y"), None);
    }

    #[test]
    fn itag_preferences() {
        let prefs = |prefer_opus, low_bitrate| AudioPrefs {
            prefer_opus,
            low_bitrate,
        };
        assert_eq!(itag_order(&prefs(false, false)), &[140, 141]);
        assert_eq!(itag_order(&prefs(true, false))[0], 251);
        assert_eq!(itag_order(&prefs(false, true))[0], 139);
        assert_ne!(prefs(false, true).family(), prefs(false, false).family());
    }
}
