//! Metadata enrichment (docs/specs/downloads.md, "Enriquecimiento de
//! metadatos"): an acoustic fingerprint is looked up in AcoustID (with the
//! user's free application key), then MusicBrainz gives the ISRC, track and
//! disc number, exact date and label. MusicBrainz allows one request per
//! second from an identified client.

use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::Value;
use tokio::sync::Mutex;

const ACOUSTID_LOOKUP: &str = "https://api.acoustid.org/v2/lookup";
const MUSICBRAINZ: &str = "https://musicbrainz.org/ws/2";
const USER_AGENT: &str = concat!(
    "Sonora/",
    env!("CARGO_PKG_VERSION"),
    " ( personal music player; https://musicbrainz.org/doc/MusicBrainz_API )"
);
/// Slightly more than MusicBrainz's one request per second.
const MB_INTERVAL: Duration = Duration::from_millis(1100);
/// Lowest AcoustID score accepted when the title also matches.
const MIN_SCORE: f64 = 0.7;
/// Score at which the fingerprint alone decides (titles may be wrong in files).
const SURE_SCORE: f64 = 0.9;

#[derive(Debug, thiserror::Error)]
pub enum MetadataError {
    #[error("AcoustID rejected the application key: {0}")]
    InvalidKey(String),
    #[error("{0}")]
    Service(String),
    #[error("network: {0}")]
    Http(String),
}

pub type Result<T> = std::result::Result<T, MetadataError>;

fn http_err(e: impl std::fmt::Display) -> MetadataError {
    MetadataError::Http(e.to_string())
}

/// What the file says about itself, to pick among fingerprint matches.
#[derive(Debug, Clone, Default)]
pub struct Known {
    pub title: String,
    pub album: Option<String>,
}

/// Metadata found for one recording.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Enrichment {
    pub recording_id: String,
    pub release_id: Option<String>,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub isrc: Option<String>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    /// "YYYY", "YYYY-MM" or "YYYY-MM-DD".
    pub date: Option<String>,
    pub label: Option<String>,
}

impl Enrichment {
    pub fn year(&self) -> Option<u16> {
        self.date.as_deref()?.get(..4)?.parse().ok()
    }
}

// ---------------------------------------------------------------- AcoustID

#[derive(Debug, Clone, Deserialize)]
struct AcoustDate {
    year: Option<u32>,
    month: Option<u32>,
    day: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
struct AcoustTrack {
    position: Option<u32>,
}

#[derive(Debug, Clone, Deserialize)]
struct AcoustMedium {
    position: Option<u32>,
    #[serde(default)]
    tracks: Vec<AcoustTrack>,
}

#[derive(Debug, Clone, Deserialize)]
struct AcoustRelease {
    id: String,
    title: Option<String>,
    date: Option<AcoustDate>,
    #[serde(default)]
    mediums: Vec<AcoustMedium>,
}

#[derive(Debug, Clone, Deserialize)]
struct AcoustArtist {
    name: String,
}

#[derive(Debug, Clone, Deserialize)]
struct AcoustRecording {
    id: String,
    title: Option<String>,
    #[serde(default)]
    artists: Vec<AcoustArtist>,
    #[serde(default)]
    releases: Vec<AcoustRelease>,
}

#[derive(Debug, Clone, Deserialize)]
struct AcoustResult {
    score: f64,
    #[serde(default)]
    recordings: Vec<AcoustRecording>,
}

/// Lowercase letters and digits only, for loose title comparison.
fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// 2: same title; 1: one contains the other ("Song (live)"); 0: different.
fn title_match(a: &str, b: &str) -> u8 {
    let (a, b) = (norm(a), norm(b));
    if a.is_empty() || b.is_empty() {
        0
    } else if a == b {
        2
    } else {
        u8::from(a.contains(&b) || b.contains(&a))
    }
}

fn date_text(d: &AcoustDate) -> Option<String> {
    let y = d.year?;
    Some(match (d.month, d.day) {
        (Some(m), Some(day)) => format!("{y:04}-{m:02}-{day:02}"),
        (Some(m), None) => format!("{y:04}-{m:02}"),
        _ => format!("{y:04}"),
    })
}

/// Picks the recording and release that fit `known` best from an AcoustID
/// lookup body. `None` when nothing is trustworthy enough.
pub fn pick(body: &Value, known: &Known) -> Result<Option<Enrichment>> {
    if body["status"] != "ok" {
        let message = body["error"]["message"]
            .as_str()
            .unwrap_or("unknown error")
            .to_owned();
        // Code 4: invalid API key.
        return Err(if body["error"]["code"] == 4 {
            MetadataError::InvalidKey(message)
        } else {
            MetadataError::Service(format!("AcoustID: {message}"))
        });
    }
    let results: Vec<AcoustResult> =
        serde_json::from_value(body["results"].clone()).unwrap_or_default();
    // (title match, score) decides; the fingerprint alone must be very sure.
    let mut best: Option<(u8, f64, &AcoustRecording)> = None;
    for r in &results {
        for rec in &r.recordings {
            let titled = rec
                .title
                .as_deref()
                .map_or(0, |t| title_match(t, &known.title));
            let ok = (titled > 0 && r.score >= MIN_SCORE) || r.score >= SURE_SCORE;
            if !ok || rec.title.is_none() {
                continue;
            }
            let better = match best {
                None => true,
                Some((bt, bs, _)) => (titled, r.score) > (bt, bs),
            };
            if better {
                best = Some((titled, r.score, rec));
            }
        }
    }
    let Some((_, _, rec)) = best else {
        return Ok(None);
    };
    let release = rec
        .releases
        .iter()
        .find(|rel| {
            let (Some(a), Some(b)) = (rel.title.as_deref(), known.album.as_deref()) else {
                return false;
            };
            norm(a) == norm(b)
        })
        .or_else(|| {
            // Otherwise the earliest dated release.
            rec.releases
                .iter()
                .filter(|r| r.date.as_ref().and_then(|d| d.year).is_some())
                .min_by_key(|r| {
                    let d = r.date.as_ref();
                    (
                        d.and_then(|d| d.year),
                        d.and_then(|d| d.month).unwrap_or(13),
                        d.and_then(|d| d.day).unwrap_or(32),
                    )
                })
        })
        .or(rec.releases.first());
    let (disc_no, track_no) = release
        .and_then(|r| r.mediums.iter().find(|m| !m.tracks.is_empty()))
        .map_or((None, None), |m| {
            (m.position, m.tracks.first().and_then(|t| t.position))
        });
    Ok(Some(Enrichment {
        recording_id: rec.id.clone(),
        release_id: release.map(|r| r.id.clone()),
        title: rec.title.clone().unwrap_or_default(),
        artists: rec.artists.iter().map(|a| a.name.clone()).collect(),
        album: release.and_then(|r| r.title.clone()),
        track_no,
        disc_no,
        date: release.and_then(|r| r.date.as_ref()).and_then(date_text),
        ..Enrichment::default()
    }))
}

// ------------------------------------------------------------- MusicBrainz

/// Adds what a MusicBrainz release (`inc=labels+recordings+isrcs`) knows
/// about the recording: ISRC, position, exact date and label.
pub fn apply_release(e: &mut Enrichment, release: &Value) {
    if let Some(date) = release["date"].as_str().filter(|d| d.len() >= 4) {
        e.date = Some(date.to_owned());
    }
    if let Some(title) = release["title"].as_str() {
        e.album = Some(title.to_owned());
    }
    e.label = release["label-info"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|li| li["label"]["name"].as_str())
        .filter(|name| *name != "[no label]")
        .map(str::to_owned)
        .or(e.label.take());
    for medium in release["media"].as_array().into_iter().flatten() {
        for track in medium["tracks"].as_array().into_iter().flatten() {
            if track["recording"]["id"] != e.recording_id.as_str() {
                continue;
            }
            e.disc_no = medium["position"]
                .as_u64()
                .and_then(|p| u32::try_from(p).ok());
            e.track_no = track["position"]
                .as_u64()
                .and_then(|p| u32::try_from(p).ok());
            if let Some(isrc) = track["recording"]["isrcs"][0].as_str() {
                e.isrc = Some(isrc.to_owned());
            }
        }
    }
}

/// Adds what a MusicBrainz recording (`inc=isrcs+releases`) knows, and
/// returns the release to look up next (the one matching the album, or the
/// first official one).
pub fn apply_recording(e: &mut Enrichment, rec: &Value, known: &Known) -> Option<String> {
    if e.isrc.is_none() {
        e.isrc = rec["isrcs"][0].as_str().map(str::to_owned);
    }
    if e.date.is_none() {
        e.date = rec["first-release-date"]
            .as_str()
            .filter(|d| d.len() >= 4)
            .map(str::to_owned);
    }
    let releases = rec["releases"].as_array()?;
    releases
        .iter()
        .find(|r| {
            known
                .album
                .as_deref()
                .zip(r["title"].as_str())
                .is_some_and(|(a, b)| norm(a) == norm(b))
        })
        .or_else(|| releases.iter().find(|r| r["status"] == "Official"))
        .or(releases.first())
        .and_then(|r| r["id"].as_str())
        .map(str::to_owned)
}

/// AcoustID + MusicBrainz client. Sequential; MusicBrainz calls are spaced
/// at least [`MB_INTERVAL`] apart.
pub struct MetadataClient {
    http: reqwest::Client,
    last_mb: Mutex<Option<Instant>>,
}

impl MetadataClient {
    pub fn new() -> Result<Self> {
        let http = sonora_common::http::with_roots(reqwest::Client::builder())
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(http_err)?;
        Ok(Self {
            http,
            last_mb: Mutex::new(None),
        })
    }

    /// Looks a fingerprint up in AcoustID.
    pub async fn acoustid(
        &self,
        key: &str,
        fingerprint: &str,
        duration_secs: u32,
        known: &Known,
    ) -> Result<Option<Enrichment>> {
        let duration = duration_secs.to_string();
        let form = [
            ("client", key),
            ("format", "json"),
            ("meta", "recordings releases tracks"),
            ("duration", duration.as_str()),
            ("fingerprint", fingerprint),
        ];
        let res = self
            .http
            .post(ACOUSTID_LOOKUP)
            .form(&form)
            .send()
            .await
            .map_err(http_err)?;
        let body: Value = res.json().await.map_err(http_err)?;
        pick(&body, known)
    }

    async fn musicbrainz(&self, path: &str) -> Result<Value> {
        for attempt in 0..2 {
            {
                let mut last = self.last_mb.lock().await;
                if let Some(at) = *last {
                    let wait = MB_INTERVAL.saturating_sub(at.elapsed());
                    tokio::time::sleep(wait).await;
                }
                *last = Some(Instant::now());
            }
            let res = self
                .http
                .get(format!("{MUSICBRAINZ}/{path}"))
                .send()
                .await
                .map_err(http_err)?;
            let status = res.status();
            // 503: over the rate limit; wait and try once more.
            if status.as_u16() == 503 && attempt == 0 {
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
            if !status.is_success() {
                return Err(MetadataError::Service(format!(
                    "MusicBrainz: HTTP {status}"
                )));
            }
            return res.json().await.map_err(http_err);
        }
        Err(MetadataError::Service("MusicBrainz: busy".into()))
    }

    /// Completes an AcoustID match with MusicBrainz details.
    /// MusicBrainz tags (genre-like words with vote counts) of the artist
    /// called `name`: the best search match with a near-identical name, or
    /// none. One request (rate limited like every MusicBrainz call).
    pub async fn artist_tags(&self, name: &str) -> Result<Vec<(String, u32)>> {
        let query = format!("artist:\"{}\"", name.replace('"', ""));
        let path = format!("artist/?query={}&fmt=json&limit=5", url_encode(&query));
        let body = self.musicbrainz(&path).await?;
        Ok(pick_artist_tags(&body, name))
    }

    pub async fn complete(&self, e: &mut Enrichment, known: &Known) -> Result<()> {
        let rec = self
            .musicbrainz(&format!(
                "recording/{}?inc=isrcs+releases&fmt=json",
                e.recording_id
            ))
            .await?;
        let from_recording = apply_recording(e, &rec, known);
        let Some(release_id) = e.release_id.clone().or(from_recording) else {
            return Ok(());
        };
        let release = self
            .musicbrainz(&format!(
                "release/{release_id}?inc=labels+recordings+isrcs&fmt=json"
            ))
            .await?;
        e.release_id = Some(release_id);
        apply_release(e, &release);
        Ok(())
    }
}

/// Percent-encodes a query value.
fn url_encode(value: &str) -> String {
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

fn normalized(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Tags of the first search result whose name matches `name` (ignoring
/// case, spaces and punctuation) with a high score.
fn pick_artist_tags(body: &Value, name: &str) -> Vec<(String, u32)> {
    let want = normalized(name);
    let Some(found) = body
        .get("artists")
        .and_then(Value::as_array)
        .and_then(|list| {
            list.iter().find(|a| {
                a.get("score").and_then(Value::as_u64).unwrap_or(0) >= 85
                    && a.get("name")
                        .and_then(Value::as_str)
                        .is_some_and(|n| normalized(n) == want)
            })
        })
    else {
        return Vec::new();
    };
    let mut tags: Vec<(String, u32)> = found
        .get("tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|t| {
                    let name = t.get("name")?.as_str()?.to_owned();
                    let count = t.get("count").and_then(Value::as_i64).unwrap_or(1).max(1) as u32;
                    Some((name, count))
                })
                .collect()
        })
        .unwrap_or_default();
    tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    tags.truncate(12);
    tags
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn lookup() -> Value {
        json!({
            "status": "ok",
            "results": [
                {"score": 0.95, "id": "a", "recordings": [{
                    "id": "rec-live", "title": "Bohemian Rhapsody (live)",
                    "artists": [{"name": "Queen"}], "releases": []
                }]},
                {"score": 0.93, "id": "b", "recordings": [{
                    "id": "rec-1", "title": "Bohemian Rhapsody",
                    "artists": [{"name": "Queen"}],
                    "releases": [
                        {"id": "rel-hits", "title": "Greatest Hits",
                         "date": {"year": 1981, "month": 10, "day": 26},
                         "mediums": [{"position": 1, "tracks": [{"position": 1}]}]},
                        {"id": "rel-opera", "title": "A Night at the Opera",
                         "date": {"year": 1975, "month": 11, "day": 21},
                         "mediums": [{"position": 1, "tracks": [{"position": 11}]}]}
                    ]
                }]}
            ]
        })
    }

    #[test]
    fn picks_the_matching_title_and_album() {
        let known = Known {
            title: "Bohemian Rhapsody".into(),
            album: Some("A Night At The Opera".into()),
        };
        let e = pick(&lookup(), &known).unwrap().unwrap();
        // The live version scores higher but its title only contains ours.
        assert_eq!(e.recording_id, "rec-1");
        assert_eq!(e.artists, ["Queen"]);
        assert_eq!(e.release_id.as_deref(), Some("rel-opera"));
        assert_eq!((e.disc_no, e.track_no), (Some(1), Some(11)));
    }

    #[test]
    fn without_album_takes_the_earliest_release() {
        let mut body = lookup();
        body["results"][0]["recordings"][0]["title"] = json!("Something else");
        body["results"][0]["score"] = json!(0.5);
        let known = Known {
            title: "Bohemian Rhapsody".into(),
            album: None,
        };
        let e = pick(&body, &known).unwrap().unwrap();
        assert_eq!(e.recording_id, "rec-1");
        assert_eq!(e.release_id.as_deref(), Some("rel-opera"));
        assert_eq!(e.album.as_deref(), Some("A Night at the Opera"));
        assert_eq!(e.date.as_deref(), Some("1975-11-21"));
        assert_eq!((e.disc_no, e.track_no), (Some(1), Some(11)));
        assert_eq!(e.year(), Some(1975));
    }

    #[test]
    fn weak_matches_with_another_title_are_rejected() {
        let body = json!({"status": "ok", "results": [
            {"score": 0.8, "recordings": [{"id": "x", "title": "Other Song"}]}
        ]});
        let known = Known {
            title: "Bohemian Rhapsody".into(),
            album: None,
        };
        assert_eq!(pick(&body, &known).unwrap(), None);
        // A very sure fingerprint wins over a wrong title in the file.
        let sure = json!({"status": "ok", "results": [
            {"score": 0.97, "recordings": [{"id": "x", "title": "Other Song"}]}
        ]});
        assert_eq!(pick(&sure, &known).unwrap().unwrap().recording_id, "x");
        // Results without recordings (unknown fingerprint) find nothing.
        let empty = json!({"status": "ok", "results": [{"score": 0.99, "id": "z"}]});
        assert_eq!(pick(&empty, &known).unwrap(), None);
    }

    #[test]
    fn a_bad_key_is_reported() {
        let body = json!({"status": "error", "error": {"code": 4, "message": "invalid API key"}});
        assert!(matches!(
            pick(&body, &Known::default()),
            Err(MetadataError::InvalidKey(_))
        ));
    }

    #[test]
    fn artist_tags_come_from_the_matching_result() {
        let body = serde_json::json!({ "artists": [
            { "name": "Other", "score": 100, "tags": [{ "name": "pop", "count": 9 }] },
            { "name": "Bad Bunny", "score": 98, "tags": [
                { "name": "latin trap", "count": 2 },
                { "name": "reggaeton", "count": 5 }
            ] }
        ] });
        let tags = pick_artist_tags(&body, "bad bunny");
        assert_eq!(tags[0], ("reggaeton".to_owned(), 5));
        assert_eq!(tags.len(), 2);
        assert!(pick_artist_tags(&body, "Nobody").is_empty());
    }

    #[test]
    fn musicbrainz_fills_isrc_position_date_and_label() {
        let mut e = Enrichment {
            recording_id: "rec-1".into(),
            ..Enrichment::default()
        };
        let rec = json!({
            "isrcs": ["GBUM71029604"],
            "first-release-date": "1975-10-31",
            "releases": [
                {"id": "rel-bootleg", "title": "Live Somewhere", "status": "Bootleg"},
                {"id": "rel-opera", "title": "A Night at the Opera", "status": "Official"}
            ]
        });
        let next = apply_recording(&mut e, &rec, &Known::default());
        assert_eq!(next.as_deref(), Some("rel-opera"));
        assert_eq!(e.isrc.as_deref(), Some("GBUM71029604"));
        let release = json!({
            "title": "A Night at the Opera",
            "date": "1975-11-21",
            "label-info": [{"label": {"name": "EMI"}}],
            "media": [
                {"position": 1, "tracks": [
                    {"position": 10, "recording": {"id": "rec-0", "isrcs": []}},
                    {"position": 11, "recording": {"id": "rec-1", "isrcs": ["GBUM71029604"]}}
                ]}
            ]
        });
        apply_release(&mut e, &release);
        assert_eq!(e.date.as_deref(), Some("1975-11-21"));
        assert_eq!(e.label.as_deref(), Some("EMI"));
        assert_eq!((e.disc_no, e.track_no), (Some(1), Some(11)));
        assert_eq!(e.album.as_deref(), Some("A Night at the Opera"));
    }
}
