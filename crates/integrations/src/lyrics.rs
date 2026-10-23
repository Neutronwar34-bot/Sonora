//! Lyrics (docs/specs/integrations.md): the LRC format and the LRCLIB API.

use serde::Deserialize;

use crate::{Error, Result};

const LRCLIB: &str = "https://lrclib.net/api";
/// Search results are only trusted within this many seconds of the track.
const DURATION_TOLERANCE_S: f64 = 3.0;

/// One line of lyrics; `time_ms` is `None` for unsynced lyrics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLine {
    pub time_ms: Option<u64>,
    pub text: String,
}

/// `mm:ss`, `mm:ss.x`, `mm:ss.xx`, `mm:ss.xxx` or `mm:ss:xx` → milliseconds.
fn parse_time(tag: &str) -> Option<u64> {
    let (min, rest) = tag.split_once(':')?;
    let min: u64 = min.trim().parse().ok()?;
    let (sec, frac) = match rest.split_once(['.', ':']) {
        Some((s, f)) => (s, f),
        None => (rest, ""),
    };
    let sec: u64 = sec.trim().parse().ok()?;
    if sec >= 60 || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // "5" = 500 ms, "05" = 50 ms, "005" = 5 ms.
    let frac_ms = match frac.len() {
        0 => 0,
        n => {
            let digits: u64 = frac[..n.min(3)].parse().ok()?;
            digits * 10u64.pow(3 - n.min(3) as u32)
        }
    };
    Some(min * 60_000 + sec * 1000 + frac_ms)
}

/// Removes word-timing tags (`<00:12.34>`, enhanced LRC) from a line.
fn strip_word_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        match rest[i..].find('>') {
            Some(j) if parse_time(&rest[i + 1..i + j]).is_some() => rest = &rest[i + j + 1..],
            _ => {
                out.push('<');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parses LRC: several time tags per line, `[offset:±ms]`, metadata tags
/// ignored. Lines come out sorted by time.
pub fn parse_lrc(text: &str) -> Vec<LyricLine> {
    let mut offset: i64 = 0;
    let mut timed: Vec<(u64, String)> = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut times = Vec::new();
        while let Some(inner) = rest.strip_prefix('[') {
            let Some(close) = inner.find(']') else { break };
            let tag = &inner[..close];
            if let Some(t) = parse_time(tag) {
                times.push(t);
            } else if let Some(v) = tag.strip_prefix("offset:") {
                offset = v.trim().trim_start_matches('+').parse().unwrap_or(0);
            }
            rest = inner[close + 1..].trim_start();
        }
        let line = strip_word_tags(rest);
        for t in times {
            timed.push((t, line.clone()));
        }
    }
    // A positive offset makes the lyrics appear sooner.
    let mut lines: Vec<LyricLine> = timed
        .into_iter()
        .map(|(t, text)| LyricLine {
            time_ms: Some((t as i64 - offset).max(0) as u64),
            text,
        })
        .collect();
    lines.sort_by_key(|l| l.time_ms);
    lines
}

/// Plain text lyrics, one entry per line (blank lines kept as stanza breaks).
pub fn plain_lines(text: &str) -> Vec<LyricLine> {
    let lines: Vec<LyricLine> = text
        .lines()
        .map(|l| LyricLine {
            time_ms: None,
            text: l.trim().to_owned(),
        })
        .collect();
    // Drop blank lines at both ends.
    let start = lines.iter().position(|l| !l.text.is_empty()).unwrap_or(0);
    let end = lines
        .iter()
        .rposition(|l| !l.text.is_empty())
        .map_or(0, |i| i + 1);
    lines.get(start..end).map(<[_]>::to_vec).unwrap_or_default()
}

/// What we know about the track we want lyrics for.
#[derive(Debug, Clone)]
pub struct LyricsQuery<'a> {
    pub artist: &'a str,
    pub title: &'a str,
    pub album: Option<&'a str>,
    pub duration_s: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LrcLibRecord {
    #[serde(default)]
    pub artist_name: String,
    pub duration: Option<f64>,
    #[serde(default)]
    pub instrumental: bool,
    pub plain_lyrics: Option<String>,
    pub synced_lyrics: Option<String>,
}

impl LrcLibRecord {
    fn has_content(&self) -> bool {
        self.instrumental
            || self
                .synced_lyrics
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
            || self
                .plain_lyrics
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
    }
}

/// Best search result for `q`: right duration (when known) or same artist,
/// synced lyrics first.
pub fn pick_best(records: Vec<LrcLibRecord>, q: &LyricsQuery<'_>) -> Option<LrcLibRecord> {
    let artist = q.artist.to_lowercase();
    let mut ok: Vec<LrcLibRecord> = records
        .into_iter()
        .filter(LrcLibRecord::has_content)
        .filter(|r| match (q.duration_s, r.duration) {
            (Some(want), Some(got)) => (got - want as f64).abs() <= DURATION_TOLERANCE_S,
            _ => {
                let a = r.artist_name.to_lowercase();
                !artist.is_empty() && (a.contains(&artist) || artist.contains(&a))
            }
        })
        .collect();
    // Stable: keeps the API's relevance order within each group.
    ok.sort_by_key(|r| r.synced_lyrics.is_none());
    ok.into_iter().next()
}

fn http_err(e: impl std::fmt::Display) -> Error {
    Error::Http(format!("lrclib: {e}"))
}

/// Exact lookup on LRCLIB, then a search. `Ok(None)`: no lyrics there.
pub async fn lrclib(
    http: &reqwest::Client,
    user_agent: &str,
    q: &LyricsQuery<'_>,
) -> Result<Option<LrcLibRecord>> {
    let mut plain_only: Option<LrcLibRecord> = None;
    let mut params: Vec<(&str, String)> = vec![
        ("artist_name", q.artist.to_owned()),
        ("track_name", q.title.to_owned()),
    ];
    if let Some(a) = q.album {
        params.push(("album_name", a.to_owned()));
    }
    if let Some(d) = q.duration_s {
        params.push(("duration", d.to_string()));
    }
    let url =
        reqwest::Url::parse_with_params(&format!("{LRCLIB}/get"), &params).map_err(http_err)?;
    let res = http
        .get(url)
        .header(reqwest::header::USER_AGENT, user_agent)
        .send()
        .await
        .map_err(http_err)?;
    if res.status() != reqwest::StatusCode::NOT_FOUND {
        let rec: LrcLibRecord = res
            .error_for_status()
            .map_err(http_err)?
            .json()
            .await
            .map_err(http_err)?;
        // Lyrics with times win at once; words only are kept in case the
        // search below has no timed version either.
        let timed = rec
            .synced_lyrics
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
        if rec.instrumental || timed {
            return Ok(Some(rec));
        }
        if rec
            .plain_lyrics
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            plain_only = Some(rec);
        }
    }
    let query = format!("{} {}", q.artist, q.title);
    let url = reqwest::Url::parse_with_params(&format!("{LRCLIB}/search"), &[("q", query)])
        .map_err(http_err)?;
    let found: Vec<LrcLibRecord> = http
        .get(url)
        .header(reqwest::header::USER_AGENT, user_agent)
        .send()
        .await
        .map_err(http_err)?
        .error_for_status()
        .map_err(http_err)?
        .json()
        .await
        .map_err(http_err)?;
    Ok(pick_best(found, q).or(plain_only))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64, text: &str) -> LyricLine {
        LyricLine {
            time_ms: Some(ms),
            text: text.into(),
        }
    }

    #[test]
    fn time_tags() {
        assert_eq!(parse_time("01:02.34"), Some(62_340));
        assert_eq!(parse_time("01:02.3"), Some(62_300));
        assert_eq!(parse_time("01:02.345"), Some(62_345));
        assert_eq!(parse_time("01:02:34"), Some(62_340));
        assert_eq!(parse_time("1:02"), Some(62_000));
        assert_eq!(parse_time("ar:Daft Punk"), None);
        assert_eq!(parse_time("01:75.00"), None);
    }

    #[test]
    fn lrc_with_repeats_metadata_and_offset() {
        let text = "[ar:Daft Punk]\n[ti:Instant Crush]\n[offset:+500]\n\
                    [00:12.00][00:40.50]Chorus line\n\
                    [00:05.00] First <00:05.50>word <00:06.00>tags\n\
                    [00:20.00]\n\
                    no tag here\n";
        assert_eq!(
            parse_lrc(text),
            [
                at(4_500, "First word tags"),
                at(11_500, "Chorus line"),
                at(19_500, ""),
                at(40_000, "Chorus line"),
            ]
        );
        // Negative offsets delay; times never go below zero.
        assert_eq!(parse_lrc("[offset:-250]\n[00:00.10]a"), [at(350, "a")]);
        assert_eq!(parse_lrc("[offset:500]\n[00:00.10]a"), [at(0, "a")]);
    }

    #[test]
    fn plain_text_keeps_stanzas_and_trims_ends() {
        let lines = plain_lines("\r\nOne\r\nTwo\r\n\r\nThree\r\n\r\n");
        let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["One", "Two", "", "Three"]);
        assert!(lines.iter().all(|l| l.time_ms.is_none()));
        assert!(plain_lines("\n\n").is_empty());
    }

    #[test]
    fn search_results_need_the_right_duration_and_prefer_synced() {
        let rec = |artist: &str, dur: f64, synced: bool| LrcLibRecord {
            artist_name: artist.into(),
            duration: Some(dur),
            instrumental: false,
            plain_lyrics: Some("la la".into()),
            synced_lyrics: synced.then(|| "[00:01.00]la la".into()),
        };
        let q = LyricsQuery {
            artist: "Daft Punk",
            title: "Instant Crush",
            album: None,
            duration_s: Some(338),
        };
        let best = pick_best(
            vec![
                rec("Daft Punk", 250.0, true),
                rec("Daft Punk", 340.0, false),
                rec("Someone", 337.0, true),
            ],
            &q,
        );
        assert_eq!(best, Some(rec("Someone", 337.0, true)));
        // Unknown duration: only the same artist counts.
        let q = LyricsQuery {
            duration_s: None,
            ..q
        };
        let best = pick_best(
            vec![rec("Other", 1.0, true), rec("Daft Punk", 1.0, false)],
            &q,
        );
        assert_eq!(best, Some(rec("Daft Punk", 1.0, false)));
        assert_eq!(pick_best(vec![], &q), None);
    }

    #[test]
    fn parses_an_lrclib_record() {
        let json = r#"{"id":1462286,"trackName":"Instant Crush","artistName":"Daft Punk",
            "albumName":"Random Access Memories","duration":338.0,"instrumental":false,
            "plainLyrics":"I didn't want","syncedLyrics":"[00:29.64] I didn't want"}"#;
        let r: LrcLibRecord = serde_json::from_str(json).unwrap();
        assert_eq!(r.duration, Some(338.0));
        assert_eq!(
            parse_lrc(r.synced_lyrics.as_deref().unwrap()),
            [at(29_640, "I didn't want")]
        );
    }
}
