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

/// Itag preference: AAC 256 kbps (141, offered to YouTube Premium accounts)
/// → AAC 128 kbps (140); with `prefer_opus`, 251 → 141 → 140; data saver:
/// 139 (AAC 48 kbps) → 140.
pub fn itag_order(prefs: &AudioPrefs) -> &'static [u64] {
    if prefs.low_bitrate {
        &[139, 140]
    } else if prefs.prefer_opus {
        &[251, 141, 140]
    } else {
        &[141, 140]
    }
}

/// A dynamic-range-compressed variant of an audio format.
fn is_drc(format: &Value) -> bool {
    format.get("isDrc").and_then(Value::as_bool) == Some(true)
        || format
            .get("xtags")
            .and_then(Value::as_str)
            .is_some_and(|x| x.contains("drc"))
        || format
            .get("url")
            .and_then(Value::as_str)
            .is_some_and(|u| u.contains("drc%3D1") || u.contains("drc=1"))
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

    // YouTube may list an itag twice: the normal file and a "DRC" one (range
    // compressed), with different bytes. Always take the normal one, so a
    // cached head and a later URL are the same file.
    let chosen = itag_order(prefs)
        .iter()
        .find_map(|itag| {
            let same: Vec<&Value> = formats
                .iter()
                .filter(|f| f.get("itag").and_then(Value::as_u64) == Some(*itag))
                .collect();
            same.iter().find(|f| !is_drc(f)).or(same.first()).copied()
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

/// A video-only stream for the video mode (docs/specs/ui-shell-and-views.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoStream {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub content_length: Option<u64>,
    /// Unix seconds after which the URL stops working.
    pub expires_at: i64,
}

/// Picks the best video-only format no taller than `max_height`: H.264 in
/// MP4 first (every WebView plays it), then VP9 in WebM.
pub fn parse_video(
    json: &Value,
    max_height: u32,
    client: &PlayerClient,
    now: i64,
) -> Result<VideoStream, PlayerFailure> {
    let status = json
        .pointer("/playabilityStatus/status")
        .and_then(Value::as_str)
        .unwrap_or("");
    match status {
        "OK" => {}
        "ERROR" => return Err(PlayerFailure::Video(status.to_owned())),
        _ => return Err(PlayerFailure::Client(status.to_owned())),
    }
    let formats = json
        .pointer("/streamingData/adaptiveFormats")
        .and_then(Value::as_array)
        .ok_or_else(|| PlayerFailure::Client("no adaptiveFormats".into()))?;
    let height = |f: &Value| f.get("height").and_then(Value::as_u64).unwrap_or(0) as u32;
    let mime = |f: &Value| {
        f.get("mimeType")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    let rank = |f: &Value| {
        let m = mime(f);
        let codec = if m.starts_with("video/mp4") && m.contains("avc1") {
            2
        } else if m.starts_with("video/webm") && m.contains("vp9") {
            1
        } else {
            0
        };
        (height(f), codec)
    };
    let chosen = formats
        .iter()
        .filter(|f| f.get("url").is_some() && rank(f).1 > 0)
        .filter(|f| (1..=max_height).contains(&height(f)))
        .max_by_key(|f| rank(f))
        .ok_or_else(|| PlayerFailure::Client("no playable video format".into()))?;
    let url = chosen
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Ok(VideoStream {
        expires_at: url_expiry(&url).unwrap_or(now + 6 * 3600),
        url,
        headers: vec![("User-Agent".into(), client.user_agent.clone())],
        mime: mime(chosen)
            .split(';')
            .next()
            .unwrap_or("video/mp4")
            .to_owned(),
        width: chosen.get("width").and_then(Value::as_u64).unwrap_or(0) as u32,
        height: height(chosen),
        content_length: chosen
            .get("contentLength")
            .and_then(Value::as_str)
            .and_then(|s| s.parse().ok()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> PlayerClient {
        serde_json::from_value(json!({
            "name": "t", "host": "www.youtube.com", "clientName": "IOS",
            "clientNameId": 5, "clientVersion": "1", "userAgent": "UA"
        }))
        .unwrap()
    }

    #[test]
    fn video_prefers_h264_at_the_highest_allowed_height() {
        let body = json!({
            "playabilityStatus": {"status": "OK"},
            "streamingData": {"adaptiveFormats": [
                {"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "url": "https://a"},
                {"itag": 134, "mimeType": "video/mp4; codecs=\"avc1.4d401e\"", "height": 360, "width": 640, "url": "https://v360?expire=1790000000"},
                {"itag": 136, "mimeType": "video/mp4; codecs=\"avc1.4d401f\"", "height": 720, "width": 1280, "url": "https://v720?expire=1790000000", "contentLength": "5000"},
                {"itag": 247, "mimeType": "video/webm; codecs=\"vp9\"", "height": 720, "url": "https://w720"},
                {"itag": 137, "mimeType": "video/mp4; codecs=\"avc1.640028\"", "height": 1080, "url": "https://v1080"},
                {"itag": 398, "mimeType": "video/mp4; codecs=\"av01.0.05M.08\"", "height": 720, "url": "https://av1"}
            ]}
        });
        let v = parse_video(&body, 720, &client(), 0).unwrap();
        assert_eq!(v.url, "https://v720?expire=1790000000");
        assert_eq!((v.width, v.height), (1280, 720));
        assert_eq!(v.mime, "video/mp4");
        assert_eq!(v.content_length, Some(5000));
        assert_eq!(v.expires_at, 1_790_000_000);
        let low = parse_video(&body, 480, &client(), 0).unwrap();
        assert_eq!(low.height, 360);
        assert!(parse_video(&body, 100, &client(), 0).is_err());
    }

    #[test]
    fn expiry_from_url() {
        let url = "https://rr1.googlevideo.com/videoplayback?expire=1790000000&ei=x&itag=140";
        assert_eq!(url_expiry(url), Some(1_790_000_000));
        assert_eq!(url_expiry("https://x/y"), None);
    }

    #[test]
    fn the_normal_variant_wins_over_drc() {
        let body = json!({
            "playabilityStatus": {"status": "OK"},
            "streamingData": {"adaptiveFormats": [
                {"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "isDrc": true,
                 "url": "https://drc?xtags=drc%3D1", "contentLength": "100"},
                {"itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
                 "url": "https://normal", "contentLength": "200"}
            ]}
        });
        let s = parse_player(&body, &AudioPrefs::default(), &client(), 0).unwrap();
        assert_eq!(s.url, "https://normal");
        assert_eq!(s.content_length, Some(200));
    }

    #[test]
    fn itag_preferences() {
        let prefs = |prefer_opus, low_bitrate| AudioPrefs {
            prefer_opus,
            low_bitrate,
        };
        assert_eq!(itag_order(&prefs(false, false)), &[141, 140]);
        assert_eq!(itag_order(&prefs(true, false))[0], 251);
        assert_eq!(itag_order(&prefs(false, true))[0], 139);
        assert_ne!(prefs(false, true).family(), prefs(false, false).family());
    }
}
