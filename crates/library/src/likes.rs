//! "Me gusta" and listening history.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sonora_common::Track;
use sonora_common::cache::unix_now;
use specta::Type;

use crate::Result;
use crate::origins::{self, LIKE};
use crate::search::{TRACK_COLUMNS, track_from_row};
use crate::tracks::upsert_tracks;

/// Likes or unlikes `track` (storing it in the library first). A like with
/// no known origin is Sonora's own; unliking removes it from every origin.
pub fn set_liked(conn: &mut Connection, track: &Track, liked: bool) -> Result<()> {
    upsert_tracks(conn, std::slice::from_ref(track))?;
    conn.prepare_cached("UPDATE tracks SET liked_at = ?2 WHERE id = ?1")?
        .execute((&track.video_id, liked.then(unix_now)))?;
    if !liked {
        origins::clear(conn, LIKE, &track.video_id)?;
    } else if origins::of(conn, LIKE, &track.video_id)?.is_empty() {
        origins::add(conn, LIKE, &track.video_id, origins::SONORA)?;
    }
    Ok(())
}

/// Likes `track` on `origin` (keeping the date of an earlier like), or
/// removes that origin; the like goes away with its last origin. Returns
/// whether the track is still liked.
pub fn set_liked_on(
    conn: &mut Connection,
    track: &Track,
    origin: &str,
    liked: bool,
) -> Result<bool> {
    if liked {
        upsert_tracks(conn, std::slice::from_ref(track))?;
        conn.prepare_cached("UPDATE tracks SET liked_at = COALESCE(liked_at, ?2) WHERE id = ?1")?
            .execute((&track.video_id, unix_now()))?;
        origins::add(conn, LIKE, &track.video_id, origin)?;
        return Ok(true);
    }
    if origins::remove(conn, LIKE, &track.video_id, origin)? > 0 {
        return Ok(true);
    }
    conn.prepare_cached("UPDATE tracks SET liked_at = NULL WHERE id = ?1")?
        .execute([&track.video_id])?;
    Ok(false)
}

/// Bulk `set_liked_on` for every origin in `on` (or `set_liked` when `on` is
/// empty), in two transactions instead of one per track. Returns, per
/// track, whether it is still liked.
pub fn set_liked_many(
    conn: &mut Connection,
    tracks: &[Track],
    on: &[&str],
    liked: bool,
) -> Result<Vec<bool>> {
    upsert_tracks(conn, tracks)?;
    let now = unix_now();
    let tx = conn.transaction()?;
    let mut kept = Vec::with_capacity(tracks.len());
    for track in tracks {
        let id = track.video_id.as_str();
        if on.is_empty() {
            tx.prepare_cached("UPDATE tracks SET liked_at = ?2 WHERE id = ?1")?
                .execute((id, liked.then_some(now)))?;
            if !liked {
                origins::clear(&tx, LIKE, id)?;
            } else if origins::of(&tx, LIKE, id)?.is_empty() {
                origins::add(&tx, LIKE, id, origins::SONORA)?;
            }
            kept.push(liked);
            continue;
        }
        let mut still = liked;
        for origin in on {
            if liked {
                tx.prepare_cached(
                    "UPDATE tracks SET liked_at = COALESCE(liked_at, ?2) WHERE id = ?1",
                )?
                .execute((id, now))?;
                origins::add(&tx, LIKE, id, origin)?;
            } else if origins::remove(&tx, LIKE, id, origin)? > 0 {
                still = true;
            } else {
                tx.prepare_cached("UPDATE tracks SET liked_at = NULL WHERE id = ?1")?
                    .execute([id])?;
                still = false;
            }
        }
        kept.push(still);
    }
    tx.commit()?;
    Ok(kept)
}

/// Ids of every liked track (the interface keeps them in a set for hearts).
pub fn liked_ids(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached("SELECT id FROM tracks WHERE liked_at IS NOT NULL")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Ids of the tracks liked on `origin`, or every liked track.
pub fn liked_ids_on(conn: &Connection, origin: Option<&str>) -> Result<Vec<String>> {
    match origin {
        None => liked_ids(conn),
        Some(o) => {
            let mut stmt = conn.prepare_cached(
                "SELECT t.id FROM tracks t JOIN library_origins o
                   ON o.kind = 'like' AND o.id = t.id AND o.origin = ?1
                 WHERE t.liked_at IS NOT NULL",
            )?;
            let rows = stmt.query_map([o], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        }
    }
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
