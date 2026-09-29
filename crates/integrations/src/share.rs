//! Links to share a song on every platform (docs/specs/base-platform.md,
//! "Compartir doble"): YouTube Music always, Spotify and a universal
//! song.link page from the free Odesli API (no key; about 10 requests per
//! minute, so answers are cached by the caller).

use serde::Serialize;
use serde_json::Value;

const ODESLI: &str = "https://api.song.link/v1-alpha.1/links";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, specta::Type)]
pub struct ShareLinks {
    pub youtube_music: Option<String>,
    pub spotify: Option<String>,
    pub apple_music: Option<String>,
    /// song.link page with buttons for every platform.
    pub universal: Option<String>,
}

pub fn youtube_music_url(video_id: &str) -> String {
    format!("https://music.youtube.com/watch?v={video_id}")
}

pub fn spotify_track_url(id: &str) -> String {
    format!("https://open.spotify.com/track/{id}")
}

/// Reads an Odesli answer.
pub fn parse_odesli(body: &Value) -> ShareLinks {
    let link = |platform: &str| {
        body["linksByPlatform"][platform]["url"]
            .as_str()
            .map(str::to_owned)
    };
    ShareLinks {
        youtube_music: link("youtubeMusic"),
        spotify: link("spotify"),
        apple_music: link("appleMusic"),
        universal: body["pageUrl"].as_str().map(str::to_owned),
    }
}

/// Asks Odesli for the links of a YouTube Music song.
pub async fn odesli(http: &reqwest::Client, video_id: &str) -> crate::Result<ShareLinks> {
    let url = url_with_query(&youtube_music_url(video_id));
    let res = http
        .get(url)
        .send()
        .await
        .map_err(|e| crate::Error::Http(e.to_string()))?;
    if !res.status().is_success() {
        return Err(crate::Error::Http(format!(
            "song.link: HTTP {}",
            res.status()
        )));
    }
    let body: Value = res
        .json()
        .await
        .map_err(|e| crate::Error::Http(e.to_string()))?;
    Ok(parse_odesli(&body))
}

fn url_with_query(target: &str) -> String {
    let encoded: String = target
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("{ODESLI}?url={encoded}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn odesli_answers_give_every_link() {
        let body = json!({
            "pageUrl": "https://song.link/y/fJ9rUzIMcZQ",
            "linksByPlatform": {
                "spotify": {"url": "https://open.spotify.com/track/7tFiyTwD0nx5a1eklYtX2J"},
                "youtubeMusic": {"url": "https://music.youtube.com/watch?v=fJ9rUzIMcZQ"},
                "appleMusic": {"url": "https://geo.music.apple.com/us/album/_/1440806041?i=1440806768"}
            }
        });
        let l = parse_odesli(&body);
        assert_eq!(
            l.universal.as_deref(),
            Some("https://song.link/y/fJ9rUzIMcZQ")
        );
        assert!(l.spotify.unwrap().ends_with("7tFiyTwD0nx5a1eklYtX2J"));
        assert!(l.apple_music.is_some());
        assert_eq!(parse_odesli(&json!({})), ShareLinks::default());
    }

    #[test]
    fn the_song_url_is_percent_encoded() {
        assert_eq!(
            url_with_query("https://music.youtube.com/watch?v=a_b-C"),
            "https://api.song.link/v1-alpha.1/links?url=https%3A%2F%2Fmusic.youtube.com%2Fwatch%3Fv%3Da_b-C"
        );
    }
}
