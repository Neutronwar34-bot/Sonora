//! Parsing of subtitle "runs" (`Artist • Album • 3:45`). Classification relies
//! on navigation endpoints and number shapes, never on run position or on
//! localized words.

use serde_json::Value;
use sonora_common::{AlbumRef, ArtistRef};

use crate::nav_str;

/// What a subtitle line contains.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RunInfo {
    pub artists: Vec<ArtistRef>,
    pub album: Option<AlbumRef>,
    pub duration_ms: Option<u64>,
    pub year: Option<u16>,
    /// Play/view count as displayed ("1,2 M de reproducciones").
    pub views: Option<String>,
}

/// Parses "3:45" or "1:02:03" into milliseconds.
pub fn parse_duration(text: &str) -> Option<u64> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let mut secs: u64 = 0;
    for (i, p) in parts.iter().enumerate() {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n: u64 = p.parse().ok()?;
        if i > 0 && n >= 60 {
            return None;
        }
        secs = secs * 60 + n;
    }
    Some(secs * 1000)
}

fn parse_year(text: &str) -> Option<u16> {
    let t = text.trim();
    (t.len() == 4 && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse().ok())?
}

/// View counts start with a digit ("1,2 M de reproducciones", "3406万回視聴").
/// A bare ASCII token like "2Pac" is an artist, not a count.
fn is_views(text: &str) -> bool {
    let t = text.trim();
    let starts_with_digit = t.chars().next().is_some_and(|c| c.is_ascii_digit());
    starts_with_digit && !(t.is_ascii() && !t.contains(' '))
}

fn browse_id(run: &Value) -> Option<&str> {
    nav_str!(run, "navigationEndpoint", "browseEndpoint", "browseId")
}

fn page_type(run: &Value) -> Option<&str> {
    nav_str!(
        run,
        "navigationEndpoint",
        "browseEndpoint",
        "browseEndpointContextSupportedConfigs",
        "browseEndpointContextMusicConfig",
        "pageType"
    )
}

fn is_album_link(run: &Value) -> bool {
    page_type(run) == Some("MUSIC_PAGE_TYPE_ALBUM")
        || browse_id(run).is_some_and(|id| id.starts_with("MPRE"))
}

/// Runs at odd positions are " • " separators; only even ones carry data.
fn data_runs(runs: &[Value]) -> impl Iterator<Item = &Value> {
    runs.iter().step_by(2)
}

/// Parses a subtitle. With `has_type_prefix`, the first unlinked run is a
/// localized type label ("Canción", "Álbum", "Artista") and is skipped.
pub fn parse_runs(runs: &[Value], has_type_prefix: bool) -> RunInfo {
    let mut info = RunInfo::default();
    let skip = usize::from(
        has_type_prefix && runs.len() > 2 && runs[0].get("navigationEndpoint").is_none(),
    );
    for run in data_runs(runs).skip(skip) {
        let Some(text) = run.get("text").and_then(Value::as_str) else {
            continue;
        };
        if run.get("navigationEndpoint").is_some() {
            if is_album_link(run) {
                info.album = Some(AlbumRef {
                    id: browse_id(run).map(str::to_owned),
                    title: text.into(),
                });
            } else {
                info.artists.push(ArtistRef {
                    id: browse_id(run).map(str::to_owned),
                    name: text.into(),
                });
            }
        } else if let Some(ms) = parse_duration(text) {
            info.duration_ms = Some(ms);
        } else if let Some(y) = parse_year(text) {
            info.year = Some(y);
        } else if is_views(text) {
            info.views = Some(text.trim().to_owned());
        } else if !text.trim().is_empty() {
            info.artists.push(ArtistRef {
                id: None,
                name: text.trim().to_owned(),
            });
        }
    }
    info
}

/// The type label of a subtitle ("Álbum", "Single", "EP"...), when present.
pub fn type_label(runs: &[Value]) -> Option<&str> {
    let first = runs.first()?;
    if first.get("navigationEndpoint").is_some() || runs.len() < 3 {
        return None;
    }
    first.get("text").and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn durations() {
        assert_eq!(parse_duration("3:45"), Some(225_000));
        assert_eq!(parse_duration("1:02:03"), Some(3_723_000));
        assert_eq!(parse_duration("0:07"), Some(7_000));
        assert_eq!(parse_duration("3:75"), None);
        assert_eq!(parse_duration("2022"), None);
        assert_eq!(parse_duration("a:bc"), None);
    }

    fn artist(name: &str, id: &str) -> Value {
        json!({"text": name, "navigationEndpoint": {"browseEndpoint": {"browseId": id,
            "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ARTIST"}}}}})
    }

    fn album(name: &str, id: &str) -> Value {
        json!({"text": name, "navigationEndpoint": {"browseEndpoint": {"browseId": id,
            "browseEndpointContextSupportedConfigs": {"browseEndpointContextMusicConfig": {"pageType": "MUSIC_PAGE_TYPE_ALBUM"}}}}})
    }

    fn sep() -> Value {
        json!({"text": " • "})
    }

    #[test]
    fn classifies_by_endpoint_not_position() {
        let runs = vec![
            json!({"text": "Canción"}),
            sep(),
            artist("Bad Bunny", "UC1"),
            json!({"text": " & "}),
            artist("Jhay Cortez", "UC2"),
            sep(),
            album("YHLQMDLG", "MPREb_x"),
            sep(),
            json!({"text": "3:25"}),
        ];
        // Joiners like " & " sit at odd positions too.
        let info = parse_runs(&runs, true);
        assert_eq!(info.artists.len(), 2);
        assert_eq!(info.artists[0].id.as_deref(), Some("UC1"));
        assert_eq!(
            info.album.as_ref().map(|a| a.title.as_str()),
            Some("YHLQMDLG")
        );
        assert_eq!(info.duration_ms, Some(205_000));
    }

    #[test]
    fn keeps_unlinked_artist_without_prefix() {
        let runs = vec![
            json!({"text": "Some Uploader"}),
            sep(),
            json!({"text": "4:01"}),
        ];
        let info = parse_runs(&runs, false);
        assert_eq!(info.artists[0].name, "Some Uploader");
        assert_eq!(info.duration_ms, Some(241_000));
    }

    #[test]
    fn views_year_and_2pac() {
        let runs = vec![
            json!({"text": "2Pac"}),
            sep(),
            json!({"text": "1,2 M de reproducciones"}),
            sep(),
            json!({"text": "1996"}),
        ];
        let info = parse_runs(&runs, false);
        assert_eq!(info.artists[0].name, "2Pac");
        assert_eq!(info.views.as_deref(), Some("1,2 M de reproducciones"));
        assert_eq!(info.year, Some(1996));
    }
}
