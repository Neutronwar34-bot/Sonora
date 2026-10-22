//! What the listener asked not to hear (like Spotify's "Hide song" and
//! "Don't play this artist"), and whether explicit songs are left out.
//! Mixes, autoplay, the DJ and recommendations skip all of it; playing a
//! list skips hidden and (when filtered) explicit songs too.

use serde::{Deserialize, Serialize};
use sonora_common::Track;
use specta::Type;

use crate::{Connection, Result, app_state};

const KEY: &str = "hidden";

/// A hidden song, with enough to list it in Settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct HiddenTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct Hidden {
    pub tracks: Vec<HiddenTrack>,
    /// Artist names, lowercase.
    pub artists: Vec<String>,
    /// Leave explicit songs out.
    pub explicit: bool,
}

impl Hidden {
    /// Whether `t` may play.
    pub fn keeps(&self, t: &Track) -> bool {
        !(self.explicit && t.explicit)
            && !self.tracks.iter().any(|h| h.id == t.video_id)
            && !t
                .artists
                .iter()
                .any(|a| self.artists.contains(&a.name.to_lowercase()))
    }

    pub fn filter(&self, tracks: Vec<Track>) -> Vec<Track> {
        if self.is_empty() {
            return tracks;
        }
        tracks.into_iter().filter(|t| self.keeps(t)).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty() && self.artists.is_empty() && !self.explicit
    }
}

pub fn get(conn: &Connection) -> Result<Hidden> {
    Ok(app_state::get(conn, KEY)?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

pub fn save(conn: &Connection, hidden: &Hidden) -> Result<()> {
    let json = serde_json::to_string(hidden).unwrap_or_default();
    app_state::set(conn, KEY, &json)
}

/// Hides a song (or shows it again).
pub fn set_track(conn: &Connection, t: &Track, hide: bool) -> Result<Hidden> {
    let mut h = get(conn)?;
    h.tracks.retain(|x| x.id != t.video_id);
    if hide {
        h.tracks.push(HiddenTrack {
            id: t.video_id.clone(),
            title: t.title.clone(),
            artist: t.artist_names(),
        });
    }
    save(conn, &h)?;
    Ok(h)
}

/// Stops (or allows again) an artist.
pub fn set_artist(conn: &Connection, name: &str, hide: bool) -> Result<Hidden> {
    let mut h = get(conn)?;
    let name = name.trim().to_lowercase();
    h.artists.retain(|x| *x != name);
    if hide && !name.is_empty() {
        h.artists.push(name);
    }
    save(conn, &h)?;
    Ok(h)
}

pub fn set_explicit(conn: &Connection, on: bool) -> Result<Hidden> {
    let mut h = get(conn)?;
    h.explicit = on;
    save(conn, &h)?;
    Ok(h)
}

#[cfg(test)]
mod tests {
    use sonora_common::{ArtistRef, TrackKind};

    use super::*;
    use crate::Database;

    fn track(id: &str, artist: &str, explicit: bool) -> Track {
        Track {
            video_id: id.into(),
            title: id.into(),
            artists: vec![ArtistRef {
                id: None,
                name: artist.into(),
            }],
            album: None,
            duration_ms: None,
            thumbnail: None,
            explicit,
            kind: TrackKind::Song,
            year: None,
        }
    }

    #[test]
    fn hidden_songs_artists_and_explicit_ones_stay_out() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            let all = vec![
                track("a", "Morat", false),
                track("b", "Bad Bunny", false),
                track("c", "Feid", true),
            ];
            assert!(get(c)?.is_empty());
            set_track(c, &all[0], true)?;
            set_artist(c, "BAD BUNNY", true)?;
            let h = get(c)?;
            let kept: Vec<String> = h
                .filter(all.clone())
                .into_iter()
                .map(|t| t.video_id)
                .collect();
            assert_eq!(kept, ["c"]);
            let h = set_explicit(c, true)?;
            assert!(h.filter(all.clone()).is_empty());
            set_track(c, &all[0], false)?;
            set_artist(c, "bad bunny", false)?;
            let h = set_explicit(c, false)?;
            assert!(h.is_empty());
            assert_eq!(h.filter(all.clone()).len(), 3);
            Ok(())
        })
        .unwrap();
    }
}
