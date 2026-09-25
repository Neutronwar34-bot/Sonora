//! "Me gusta" and listening history.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sonora_common::Track;
use sonora_common::cache::unix_now;
use specta::Type;

use crate::Result;
use crate::search::{TRACK_COLUMNS, track_from_row};
use crate::tracks::upsert_tracks;

/// Likes or unlikes `track` (storing it in the library first).
pub fn set_liked(conn: &mut Connection, track: &Track, liked: bool) -> Result<()> {
    upsert_tracks(conn, std::slice::from_ref(track))?;
    conn.prepare_cached("UPDATE tracks SET liked_at = ?2 WHERE id = ?1")?
        .execute((&track.video_id, liked.then(unix_now)))?;
    Ok(())
}

/// Ids of every liked track (the interface keeps them in a set for hearts).
pub fn liked_ids(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached("SELECT id FROM tracks WHERE liked_at IS NOT NULL")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlayEntry {
    pub track: Track,
    /// Unix seconds.
    pub played_at: i64,
}

/// Most recent plays first (skips excluded).
pub fn recent_plays(conn: &Connection, offset: u32, limit: u32) -> Result<Vec<PlayEntry>> {
    let sql = format!(
        "SELECT {TRACK_COLUMNS}, p.played_at FROM plays p
         JOIN tracks t ON t.id = p.track_id
         WHERE p.skipped = 0
         ORDER BY p.played_at DESC, p.id DESC
         LIMIT ?1 OFFSET ?2"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map((limit.min(500), offset), |r| {
        Ok(PlayEntry {
            track: track_from_row(r)?,
            played_at: r.get(11)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[cfg(test)]
mod tests {
    use sonora_common::{ArtistRef, TrackKind};

    use super::*;
    use crate::Database;
    use crate::tracks::{Play, record_play};

    fn track(id: &str) -> Track {
        Track {
            video_id: id.into(),
            title: id.to_uppercase(),
            artists: vec![ArtistRef {
                id: None,
                name: "A".into(),
            }],
            album: None,
            duration_ms: Some(1000),
            thumbnail: None,
            explicit: false,
            kind: TrackKind::Song,
            year: None,
        }
    }

    #[test]
    fn like_unlike_and_history() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            set_liked(c, &track("a"), true)?;
            set_liked(c, &track("b"), true)?;
            set_liked(c, &track("a"), false)?;
            for (id, at, skipped) in [("a", 10, false), ("b", 20, true), ("c", 30, false)] {
                record_play(
                    c,
                    &Play {
                        track: track(id),
                        played_ms: 500,
                        skipped,
                        context: None,
                        played_at: at,
                    },
                )?;
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(db.read(liked_ids).unwrap(), ["b"]);
        let history: Vec<String> = db
            .read(|c| recent_plays(c, 0, 10))
            .unwrap()
            .into_iter()
            .map(|p| p.track.video_id)
            .collect();
        assert_eq!(history, ["c", "a"]);
    }
}
