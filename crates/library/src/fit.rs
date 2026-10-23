//! Whether a recommended song fits the listener (T5.9): radios from YouTube
//! Music follow what everyone plays after a song, and sometimes drift far
//! from this listener (a Hindi ballad after metal and k-pop). Songs in a
//! script the listener (almost) never plays, or by an artist whose known
//! genre they never play, are kept out; artists they already know always
//! fit.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;
use sonora_common::Track;

use crate::Result;
use crate::taste;

/// Writing systems told apart (Latin covers accented letters too).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Script {
    Latin,
    Hangul,
    Japanese,
    Han,
    Indic,
    Arabic,
    Cyrillic,
    Thai,
    Hebrew,
    Greek,
}

fn script_of_char(c: char) -> Option<Script> {
    let u = c as u32;
    Some(match u {
        0x41..=0x5A | 0x61..=0x7A | 0xC0..=0x24F => Script::Latin,
        0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F => Script::Hangul,
        0x3040..=0x30FF => Script::Japanese,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF => Script::Han,
        0x0900..=0x0DFF => Script::Indic,
        0x0600..=0x06FF | 0x0750..=0x077F | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF => Script::Arabic,
        0x0400..=0x04FF => Script::Cyrillic,
        0x0E00..=0x0E7F => Script::Thai,
        0x0590..=0x05FF => Script::Hebrew,
        0x0370..=0x03FF => Script::Greek,
        _ => return None,
    })
}

/// The script a title is written in: the most used non-Latin one when there
/// is any ("तुम ही हो (Official Video)" is Indic), Latin otherwise; kana
/// makes Chinese characters Japanese.
pub fn script_of(text: &str) -> Option<Script> {
    let mut counts: HashMap<Script, usize> = HashMap::new();
    for c in text.chars() {
        if let Some(s) = script_of_char(c) {
            *counts.entry(s).or_default() += 1;
        }
    }
    if counts.contains_key(&Script::Japanese) {
        return Some(Script::Japanese);
    }
    counts
        .iter()
        .filter(|(s, _)| **s != Script::Latin)
        .max_by_key(|(_, n)| **n)
        .map(|(s, _)| *s)
        .or_else(|| counts.contains_key(&Script::Latin).then_some(Script::Latin))
}

/// Artists similar to the listener's (Last.fm, what everyone listens to):
/// app_state, JSON `{ "fetched_at": unix s, "artists": [lowercase names] }`.
pub const SIMILAR_KEY: &str = "taste.similar";

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Similar {
    pub fetched_at: i64,
    pub artists: Vec<String>,
}

pub fn similar(conn: &Connection) -> Result<Similar> {
    Ok(crate::app_state::get(conn, SIMILAR_KEY)?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

pub fn save_similar(conn: &Connection, s: &Similar) -> Result<()> {
    let json = serde_json::to_string(s).unwrap_or_default();
    crate::app_state::set(conn, SIMILAR_KEY, &json)
}

/// Below this share (and with fewer songs than `SCRIPT_MIN_SONGS`) the
/// listener doesn't play that script.
const SCRIPT_MIN_SHARE: f64 = 0.005;
const SCRIPT_MIN_SONGS: usize = 8;
/// A genre the listener plays less than this is not theirs.
const GENRE_MIN_WEIGHT: f64 = 0.02;

#[derive(Debug, Default)]
pub struct TasteFit {
    scripts: HashSet<Script>,
    /// Lowercase names of artists the listener has (liked, saved, followed,
    /// played, or among Spotify's most played).
    artists: HashSet<String>,
    /// Artists similar to theirs (Last.fm): near their taste too.
    similar: HashSet<String>,
    /// Genres the listener plays; empty when genres aren't known yet.
    genres: HashSet<&'static str>,
    /// Main genre of artists with known tags, by artist id.
    artist_genre: HashMap<String, &'static str>,
}

impl TasteFit {
    /// From the library (nothing known yet: everything fits).
    pub fn load(conn: &Connection, now: i64) -> Result<Self> {
        let mut stmt = conn.prepare_cached(
            "SELECT title, artist_names FROM tracks
              WHERE liked_at IS NOT NULL OR play_count > 0
                 OR id IN (SELECT track_id FROM playlist_items)",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut per_script: HashMap<Script, usize> = HashMap::new();
        let mut artists = HashSet::new();
        let mut total = 0usize;
        for row in rows {
            let (title, names) = row?;
            total += 1;
            if let Some(s) = script_of(&format!("{title} {names}")) {
                *per_script.entry(s).or_default() += 1;
            }
            artists.extend(names.split(", ").map(|n| n.trim().to_lowercase()));
        }
        let mut scripts: HashSet<Script> = per_script
            .iter()
            .filter(|(_, n)| {
                **n >= SCRIPT_MIN_SONGS || **n as f64 >= total as f64 * SCRIPT_MIN_SHARE
            })
            .map(|(s, _)| *s)
            .collect();
        scripts.insert(Script::Latin);
        let mut followed =
            conn.prepare_cached("SELECT name FROM artists WHERE followed_at IS NOT NULL")?;
        for name in followed.query_map([], |r| r.get::<_, String>(0))? {
            artists.insert(name?.to_lowercase());
        }
        for (name, _) in taste::external(conn)?.artists {
            artists.insert(name.to_lowercase());
        }
        artists.remove("");
        let affinity = taste::artist_affinity(conn, now)?;
        let tags = taste::all_tags(conn)?;
        let genres = taste::genre_weights(&affinity, &tags)
            .into_iter()
            .filter(|(_, w)| *w >= GENRE_MIN_WEIGHT)
            .map(|(g, _)| g)
            .collect();
        let artist_genre = tags
            .iter()
            .filter_map(|(id, t)| Some((id.clone(), taste::main_genre(t)?)))
            .collect();
        let similar = similar(conn)?.artists.into_iter().collect();
        Ok(Self {
            scripts,
            artists,
            similar,
            genres,
            artist_genre,
        })
    }

    /// Whether `t` belongs near what the listener plays.
    pub fn fits(&self, t: &Track) -> bool {
        let known = t.artists.iter().any(|a| {
            let name = a.name.to_lowercase();
            self.artists.contains(&name) || self.similar.contains(&name)
        });
        if known {
            return true;
        }
        let names: Vec<&str> = t.artists.iter().map(|a| a.name.as_str()).collect();
        if let Some(s) = script_of(&format!("{} {}", t.title, names.join(" ")))
            && !self.scripts.contains(&s)
        {
            return false;
        }
        let genre = t
            .artists
            .iter()
            .filter_map(|a| a.id.as_ref())
            .find_map(|id| self.artist_genre.get(id));
        match genre {
            Some(g) if !self.genres.is_empty() => self.genres.contains(g),
            _ => true,
        }
    }

    /// The songs that fit, unless fewer than `min` do (then all of them: a
    /// short list beats an empty one).
    pub fn keep(&self, tracks: Vec<Track>, min: usize) -> Vec<Track> {
        let fitting: Vec<Track> = tracks.iter().filter(|t| self.fits(t)).cloned().collect();
        if fitting.len() >= min.min(tracks.len()) {
            fitting
        } else {
            tracks
        }
    }
}

#[cfg(test)]
mod tests {
    use sonora_common::{ArtistRef, TrackKind};

    use super::*;

    fn track(title: &str, artist: &str, id: Option<&str>) -> Track {
        Track {
            video_id: title.into(),
            title: title.into(),
            artists: vec![ArtistRef {
                id: id.map(str::to_owned),
                name: artist.into(),
            }],
            album: None,
            duration_ms: None,
            thumbnail: None,
            explicit: false,
            kind: TrackKind::Song,
            year: None,
        }
    }

    #[test]
    fn scripts_are_told_apart() {
        assert_eq!(script_of("Provenza"), Some(Script::Latin));
        assert_eq!(script_of("Canción ñandú"), Some(Script::Latin));
        assert_eq!(script_of("तुम ही हो (Official Video)"), Some(Script::Indic));
        assert_eq!(script_of("다이너마이트 Dynamite"), Some(Script::Hangul));
        assert_eq!(script_of("夜に駆ける"), Some(Script::Japanese));
        assert_eq!(script_of("月亮代表我的心"), Some(Script::Han));
        assert_eq!(script_of("123 !!"), None);
    }

    #[test]
    fn far_away_songs_dont_fit() {
        let fit = TasteFit {
            scripts: [Script::Latin, Script::Hangul].into_iter().collect(),
            artists: ["metallica".to_owned()].into_iter().collect(),
            similar: ["slayer".to_owned()].into_iter().collect(),
            genres: ["metal", "electronic", "kpop"].into_iter().collect(),
            artist_genre: [
                ("UCbollywood".to_owned(), "pop"),
                ("UCdj".to_owned(), "electronic"),
            ]
            .into_iter()
            .collect(),
        };
        assert!(fit.fits(&track("Enter Sandman", "Metallica", None)));
        assert!(fit.fits(&track("Next Level", "aespa", None)));
        assert!(fit.fits(&track("다이너마이트", "BTS", None)));
        assert!(!fit.fits(&track("तुम ही हो", "Arijit Singh", None)));
        assert!(!fit.fits(&track("Tum Hi Ho", "Arijit Singh", Some("UCbollywood"))));
        assert!(fit.fits(&track("Strobe", "deadmau5", Some("UCdj"))));
        // Similar to theirs (Last.fm): fits even with a genre they don't play.
        assert!(fit.fits(&track("Raining Blood", "Slayer", Some("UCbollywood"))));
        // Too few fitting songs: all of them stay.
        let all = vec![track("तुम ही हो", "X", None), track("Song", "Y", None)];
        assert_eq!(fit.keep(all.clone(), 2).len(), 2);
        assert_eq!(fit.keep(all, 1).len(), 1);
    }
}
