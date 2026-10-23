//! Lyrics for a track (docs/specs/integrations.md). Sources, first hit wins:
//! a `.lrc` next to the local or downloaded file (the user's own), LRCLIB,
//! then YouTube Music. Results, and misses, are kept in the `lyrics` table.

use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use sonora_common::cache::unix_now;
use sonora_common::{Track, TrackKind, WatchSeed};
use sonora_integrations::lyrics::{self, LyricLine, LyricsQuery};
use sonora_library::Database;
use sonora_library::lyrics::StoredLyrics;
use specta::Type;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Found lyrics are refreshed after this long; misses are retried sooner.
const FOUND_TTL: i64 = 180 * 24 * 3600;
const MISS_TTL: i64 = 3 * 24 * 3600;
/// Lyrics without times are looked up again after this long: a timed
/// version often appears on LRCLIB later.
const UNSYNCED_TTL: i64 = 7 * 24 * 3600;

#[derive(Debug, Clone, Serialize, Type)]
pub struct LyricLineView {
    /// `None` for unsynced lyrics.
    pub time_ms: Option<u64>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct LyricsView {
    /// `lrclib`, `ytm` or `file`.
    pub source: String,
    pub synced: bool,
    /// The track has no words (LRCLIB says so).
    pub instrumental: bool,
    pub lines: Vec<LyricLineView>,
    /// User correction in ms; positive shows lines later.
    pub offset_ms: i32,
    /// Provider credit, e.g. "Source: LyricFind".
    pub credit: Option<String>,
}

impl LyricsView {
    /// The words without timing, one line each.
    pub fn plain_text(&self) -> String {
        let lines: Vec<&str> = self.lines.iter().map(|l| l.text.as_str()).collect();
        lines.join("\n")
    }

    /// LRC text for synced lyrics (the user's offset applied).
    pub fn to_lrc(&self) -> Option<String> {
        if !self.synced {
            return None;
        }
        let mut out = String::new();
        for l in &self.lines {
            let ms = (l.time_ms? as i64 + i64::from(self.offset_ms)).max(0);
            let (min, sec, cs) = (ms / 60_000, ms / 1000 % 60, ms / 10 % 100);
            out.push_str(&format!("[{min:02}:{sec:02}.{cs:02}]{}\n", l.text));
        }
        Some(out)
    }
}

fn view(source: &str, synced: Option<&str>, plain: Option<&str>) -> LyricsView {
    let timed = synced.map(lyrics::parse_lrc).unwrap_or_default();
    let is_synced = !timed.is_empty();
    let lines: Vec<LyricLine> = if is_synced {
        timed
    } else {
        plain.map(lyrics::plain_lines).unwrap_or_default()
    };
    LyricsView {
        source: source.to_owned(),
        synced: is_synced,
        instrumental: lines.is_empty(),
        lines: lines
            .into_iter()
            .map(|l| LyricLineView {
                time_ms: l.time_ms,
                text: l.text,
            })
            .collect(),
        offset_ms: 0,
        credit: None,
    }
}

fn from_stored(s: &StoredLyrics) -> Option<LyricsView> {
    if s.source == "none" {
        return None;
    }
    Some(LyricsView {
        offset_ms: s.offset_ms as i32,
        credit: s.credit.clone(),
        ..view(&s.source, s.synced.as_deref(), s.plain.as_deref())
    })
}

/// A `.lrc` (or `.txt`) next to the audio file.
fn sidecar(audio: &Path) -> Option<LyricsView> {
    for (ext, synced) in [("lrc", true), ("txt", false)] {
        let path = audio.with_extension(ext);
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        let v = if synced {
            view("file", Some(&text), Some(&text))
        } else {
            view("file", None, Some(&text))
        };
        if !v.lines.is_empty() {
            return Some(v);
        }
    }
    None
}

/// Title as a lyrics site knows it: music videos lose "Artist - " and
/// "(Official Video)"-style suffixes.
pub fn search_title(track: &Track) -> String {
    if track.kind == TrackKind::Song {
        return track.title.clone();
    }
    let artists: Vec<String> = track.artists.iter().map(|a| a.name.clone()).collect();
    let title = sonora_sync::matcher::strip_artist_prefix(&track.title, &artists);
    let cut = title.find(['(', '[']).unwrap_or(title.len());
    let t = title[..cut].trim();
    if t.is_empty() { title } else { t }.to_owned()
}

enum Fetched {
    Found {
        source: &'static str,
        synced: Option<String>,
        plain: Option<String>,
        credit: Option<String>,
    },
    Missing,
    /// Every source failed (network): don't remember a miss.
    Failed,
}

async fn fetch(state: &AppState, track: &Track) -> Fetched {
    let mut failed = false;
    let Ok(http) = sonora_common::http::shared() else {
        return Fetched::Failed;
    };
    let artist = track.artists.first().map_or("", |a| a.name.as_str());
    let title = search_title(track);
    let q = LyricsQuery {
        artist,
        title: &title,
        album: track
            .album
            .as_ref()
            .filter(|_| track.kind == TrackKind::Song)
            .map(|a| a.title.as_str()),
        duration_s: track.duration_ms.map(|ms| (ms + 500) / 1000),
    };
    let ua = format!("Sonora/{} (uso personal)", env!("CARGO_PKG_VERSION"));
    match lyrics::lrclib(http, &ua, &q).await {
        Ok(Some(rec)) => {
            return Fetched::Found {
                source: "lrclib",
                synced: rec.synced_lyrics.filter(|s| !s.trim().is_empty()),
                plain: rec.plain_lyrics.filter(|s| !s.trim().is_empty()),
                credit: None,
            };
        }
        Ok(None) => {}
        Err(e) => {
            tracing::debug!(id = track.video_id, "lrclib: {e}");
            failed = true;
        }
    }
    if let Some(ytm) = &state.ytm {
        let seed = WatchSeed {
            video_id: Some(track.video_id.clone()),
            playlist_id: None,
            params: None,
        };
        let found = match ytm.get_watch_playlist(&seed, false, None).await {
            Ok(w) => match w.lyrics_id {
                Some(id) => ytm.get_lyrics(&id).await.map_err(|e| e.to_string()),
                None => Ok(None),
            },
            Err(e) => Err(e.to_string()),
        };
        match found {
            Ok(Some(l)) => {
                return Fetched::Found {
                    source: "ytm",
                    synced: None,
                    plain: Some(l.text),
                    credit: l.source,
                };
            }
            Ok(None) => return Fetched::Missing,
            Err(e) => {
                tracing::debug!(id = track.video_id, "ytm lyrics: {e}");
                failed = true;
            }
        }
    }
    if failed {
        Fetched::Failed
    } else {
        Fetched::Missing
    }
}

async fn read<R: Send + 'static>(
    db: &Arc<Database>,
    f: impl FnOnce(&sonora_library::Connection) -> sonora_library::Result<R> + Send + 'static,
) -> AppResult<R> {
    let db = db.clone();
    Ok(tauri::async_runtime::spawn_blocking(move || db.read(f))
        .await
        .map_err(|e| AppError::internal(e.to_string()))??)
}

/// Lyrics for `track`, fetching them when they aren't cached (or are stale).
pub async fn get(state: &AppState, track: &Track) -> AppResult<Option<LyricsView>> {
    let db = state.db().await?;
    let id = track.video_id.clone();
    let stored = read(&db, {
        let id = id.clone();
        move |c| sonora_library::lyrics::get(c, &id)
    })
    .await?;
    let offset = stored.as_ref().map_or(0, |s| s.offset_ms as i32);

    let local = read(&db, {
        let id = id.clone();
        move |c| sonora_library::tracks::local_file(c, &id)
    })
    .await?;
    if let Some(v) = local.as_deref().map(Path::new).and_then(sidecar) {
        return Ok(Some(LyricsView {
            offset_ms: offset,
            ..v
        }));
    }

    let now = unix_now();
    let offline = state.settings.lock().is_ok_and(|s| s.storage.offline_mode);
    if let Some(s) = &stored {
        let ttl = if s.source == "none" {
            MISS_TTL
        } else if s.synced.is_none() {
            UNSYNCED_TTL
        } else {
            FOUND_TTL
        };
        if offline || now - s.fetched_at < ttl {
            return Ok(from_stored(s));
        }
    }
    if offline {
        return Ok(None);
    }

    let (source, synced, plain, credit) = match fetch(state, track).await {
        Fetched::Found {
            source,
            synced,
            plain,
            credit,
        } => (source, synced, plain, credit),
        Fetched::Missing => ("none", None, None, None),
        // Keep whatever we had (possibly stale) rather than nothing.
        Fetched::Failed => return Ok(stored.as_ref().and_then(from_stored)),
    };
    let row = StoredLyrics {
        source: source.to_owned(),
        synced,
        plain,
        credit,
        fetched_at: now,
        offset_ms: i64::from(offset),
    };
    let saved = row.clone();
    db.write(move |c| {
        sonora_library::lyrics::put(
            c,
            &id,
            &saved.source,
            saved.synced.as_deref(),
            saved.plain.as_deref(),
            saved.credit.as_deref(),
        )
    })
    .await?;
    Ok(from_stored(&row))
}

#[cfg(test)]
mod tests {
    use sonora_common::ArtistRef;

    use super::*;

    fn track(title: &str, kind: TrackKind) -> Track {
        Track {
            video_id: "x".into(),
            title: title.into(),
            artists: vec![ArtistRef {
                id: None,
                name: "Daft Punk".into(),
            }],
            album: None,
            duration_ms: None,
            thumbnail: None,
            explicit: false,
            kind,
            year: None,
        }
    }

    #[test]
    fn video_titles_are_cleaned_for_lookups() {
        let v = track(
            "Daft Punk - Instant Crush (Official Video) ft. Julian Casablancas",
            TrackKind::Video,
        );
        assert_eq!(search_title(&v), "Instant Crush");
        let s = track("Instant Crush (feat. Julian Casablancas)", TrackKind::Song);
        assert_eq!(search_title(&s), s.title);
        assert_eq!(search_title(&track("(Intro)", TrackKind::Video)), "(Intro)");
    }

    #[test]
    fn synced_wins_and_empty_means_instrumental() {
        let v = view("lrclib", Some("[00:01.00]a\n[00:02.00]b"), Some("a\nb"));
        assert!(v.synced && !v.instrumental);
        assert_eq!(v.lines[1].time_ms, Some(2_000));
        let v = view("ytm", None, Some("a\n\nb"));
        assert!(!v.synced);
        assert_eq!(v.lines.len(), 3);
        assert!(view("lrclib", None, None).instrumental);
        // An LRC with no time tags is read as plain text.
        let v = view("file", Some("just words"), Some("just words"));
        assert!(!v.synced && v.lines[0].text == "just words");
    }

    #[test]
    fn lrc_round_trip_with_offset() {
        let mut v = view("lrclib", Some("[00:01.00]a\n[01:02.34]b"), None);
        v.offset_ms = 500;
        assert_eq!(v.to_lrc().as_deref(), Some("[00:01.50]a\n[01:02.84]b\n"));
        assert_eq!(v.plain_text(), "a\nb");
        assert_eq!(view("ytm", None, Some("a")).to_lrc(), None);
    }

    #[test]
    fn sidecar_lrc_next_to_the_audio() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("song.m4a");
        assert!(sidecar(&audio).is_none());
        std::fs::write(dir.path().join("song.lrc"), "[00:03.00]hello").unwrap();
        let v = sidecar(&audio).unwrap();
        assert_eq!((v.source.as_str(), v.synced), ("file", true));
    }
}
