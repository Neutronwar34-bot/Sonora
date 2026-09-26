//! SponsorBlock (docs/specs/integrations.md): segments of music videos that
//! aren't music (talking intros, outros). Queried with the privacy-preserving
//! hash prefix and filtered locally.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Error, Result};

const API: &str = "https://sponsor.ajay.app/api/skipSegments";

/// A range to skip, in milliseconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub category: String,
}

#[derive(Deserialize)]
struct VideoEntry {
    #[serde(rename = "videoID")]
    video_id: String,
    segments: Vec<RawSegment>,
}

#[derive(Deserialize)]
struct RawSegment {
    category: String,
    #[serde(rename = "actionType", default)]
    action_type: String,
    segment: [f64; 2],
}

/// First 4 hex digits of sha256(video id): the server never learns which
/// video we are asking about.
pub fn hash_prefix(video_id: &str) -> String {
    let digest = Sha256::digest(video_id.as_bytes());
    digest.iter().take(2).map(|b| format!("{b:02x}")).collect()
}

/// Picks `video_id`'s skip segments out of a hash-prefix response.
pub fn parse(json: &str, video_id: &str) -> Result<Vec<Segment>> {
    let entries: Vec<VideoEntry> =
        serde_json::from_str(json).map_err(|e| Error::Media(format!("sponsorblock: {e}")))?;
    let mut out: Vec<Segment> = entries
        .into_iter()
        .filter(|e| e.video_id == video_id)
        .flat_map(|e| e.segments)
        .filter(|s| s.action_type.is_empty() || s.action_type == "skip")
        .filter(|s| s.segment[1] > s.segment[0] && s.segment[0] >= 0.0)
        .map(|s| Segment {
            start_ms: (s.segment[0] * 1000.0) as u64,
            end_ms: (s.segment[1] * 1000.0) as u64,
            category: s.category,
        })
        .collect();
    out.sort_by_key(|s| s.start_ms);
    Ok(out)
}

/// Fetches the segments of `video_id` in `categories`. A 404 means "none".
pub async fn fetch(
    http: &reqwest::Client,
    video_id: &str,
    categories: &[String],
) -> Result<Vec<Segment>> {
    let cats = serde_json::to_string(categories).unwrap_or_else(|_| "[]".into());
    let url = reqwest::Url::parse_with_params(
        &format!("{API}/{}", hash_prefix(video_id)),
        &[("categories", cats)],
    )
    .map_err(|e| Error::Media(format!("sponsorblock: {e}")))?;
    let res = http
        .get(url)
        .send()
        .await
        .map_err(|e| Error::Media(format!("sponsorblock: {e}")))?;
    if res.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    let body = res
        .error_for_status()
        .map_err(|e| Error::Media(format!("sponsorblock: {e}")))?
        .text()
        .await
        .map_err(|e| Error::Media(format!("sponsorblock: {e}")))?;
    parse(&body, video_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_is_the_first_four_hex_digits() {
        // sha256("a5uQMwRMHcs") starts with 9564 (checked with sha256sum).
        assert_eq!(hash_prefix("a5uQMwRMHcs"), "9564");
    }

    #[test]
    fn keeps_only_this_video_and_skip_actions() {
        let json = r#"[
          {"videoID":"other","segments":[{"category":"music_offtopic","actionType":"skip","segment":[1,2]}]},
          {"videoID":"gDk21lr2FiM","segments":[
            {"category":"music_offtopic","actionType":"skip","segment":[187.509,198.828]},
            {"category":"music_offtopic","actionType":"skip","segment":[0,14.471]},
            {"category":"music_offtopic","actionType":"mute","segment":[50,60]},
            {"category":"music_offtopic","actionType":"skip","segment":[30,20]}
          ]}
        ]"#;
        let segs = parse(json, "gDk21lr2FiM").unwrap();
        assert_eq!(
            segs,
            [
                Segment {
                    start_ms: 0,
                    end_ms: 14_471,
                    category: "music_offtopic".into()
                },
                Segment {
                    start_ms: 187_509,
                    end_ms: 198_828,
                    category: "music_offtopic".into()
                },
            ]
        );
        assert!(parse("[]", "x").unwrap().is_empty());
    }
}
