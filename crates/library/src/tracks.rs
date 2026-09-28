//! Tracks, their artists/albums, and listening history.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sonora_common::cache::unix_now;
use sonora_common::{Track, TrackKind};

use crate::Result;

/// Inserts or refreshes tracks (and their artists and album) in one transaction.
/// User data (likes, play counts, download paths) is never overwritten.
pub fn upsert_tracks(conn: &mut Connection, tracks: &[Track]) -> Result<()> {
    let now = unix_now();
    let tx = conn.transaction()?;
    {
        let mut artist = tx.prepare_cached(
            "INSERT INTO artists (id, name, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, updated_at = excluded.updated_at",
        )?;
        let mut album = tx.prepare_cached(
            "INSERT INTO albums (id, title, artist_names, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET title = excluded.title, updated_at = excluded.updated_at",
        )?;
        let mut track = tx.prepare_cached(
            "INSERT INTO tracks (id, title, artist_names, album_id, album_title, duration_ms,
                                 thumb_url, kind, explicit, year, added_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)
             ON CONFLICT(id) DO UPDATE SET
               title = excluded.title, artist_names = excluded.artist_names,
               album_id = COALESCE(excluded.album_id, tracks.album_id),
               album_title = COALESCE(excluded.album_title, tracks.album_title),
               duration_ms = COALESCE(excluded.duration_ms, tracks.duration_ms),
               thumb_url = COALESCE(excluded.thumb_url, tracks.thumb_url),
               explicit = excluded.explicit,
               year = COALESCE(excluded.year, tracks.year),
               updated_at = excluded.updated_at",
        )?;
        let mut link = tx.prepare_cached(
            "INSERT OR IGNORE INTO track_artists (track_id, artist_id, position) VALUES (?1, ?2, ?3)",
        )?;
        for t in tracks {
            let artist_names = t.artist_names();
            let album_id = t.album.as_ref().and_then(|a| a.id.clone());
            if let (Some(id), Some(a)) = (&album_id, &t.album) {
                album.execute((id, &a.title, &artist_names, now))?;
            }
            track.execute((
                &t.video_id,
                &t.title,
                &artist_names,
                &album_id,
                t.album.as_ref().map(|a| a.title.as_str()),
                t.duration_ms.map(|d| d as i64),
                t.thumbnail.as_ref().map(|th| th.url.as_str()),
                t.kind.as_str(),
                t.explicit,
                t.year,
                now,
            ))?;
            for (pos, a) in t.artists.iter().enumerate() {
                if let Some(id) = &a.id {
                    artist.execute((id, &a.name, now))?;
                    link.execute((&t.video_id, id, pos as i64))?;
                }
            }
        }
    }
    tx.commit()?;
    Ok(())
}

/// A track of the library by id.
pub fn get(conn: &Connection, id: &str) -> Result<Option<Track>> {
    let sql = format!(
        "SELECT {} FROM tracks t WHERE t.id = ?1",
        crate::search::TRACK_COLUMNS
    );
    Ok(conn
        .prepare_cached(&sql)?
        .query_row([id], crate::search::track_from_row)
        .optional()?)
}

pub fn track_exists(conn: &Connection, id: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM tracks WHERE id = ?1")?
        .query_row([id], |_| Ok(()))
        .optional()?
        .is_some())
}

/// Local file for a track, if it was downloaded or imported.
pub fn local_file(conn: &Connection, id: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT COALESCE(download_path, local_path) FROM tracks WHERE id = ?1")?
        .query_row([id], |r| r.get::<_, Option<String>>(0))
        .optional()?
        .flatten())
}

/// Stores a track's integrated loudness in LUFS (`tracks.loudness_db`).
pub fn set_loudness(conn: &Connection, id: &str, lufs: f64) -> Result<()> {
    conn.prepare_cached("UPDATE tracks SET loudness_db = ?2 WHERE id = ?1")?
        .execute((id, lufs))?;
    Ok(())
}

/// Stores what fingerprinting found: the ISRC and the release year (known
/// values are kept when nothing new was found).
pub fn set_identifiers(
    conn: &Connection,
    id: &str,
    isrc: Option<&str>,
    year: Option<u16>,
) -> Result<()> {
    conn.prepare_cached(
        "UPDATE tracks SET isrc = COALESCE(?2, isrc), year = COALESCE(?3, year) WHERE id = ?1",
    )?
    .execute((id, isrc, year))?;
    Ok(())
}

/// Loudness (LUFS) of a track, and the average of its album's known tracks.
pub fn loudness(conn: &Connection, id: &str) -> Result<(Option<f64>, Option<f64>)> {
    Ok(conn
        .prepare_cached(
            "SELECT t.loudness_db,
                    (SELECT avg(o.loudness_db) FROM tracks o
                      WHERE t.album_id IS NOT NULL AND o.album_id = t.album_id
                        AND o.loudness_db IS NOT NULL)
               FROM tracks t WHERE t.id = ?1",
        )?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .unwrap_or((None, None)))
}

/// Ids of tracks played (not skipped) since `since` (Unix seconds).
pub fn played_since(conn: &Connection, since: i64) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT track_id FROM plays WHERE played_at >= ?1 AND skipped = 0",
    )?;
    let rows = stmt.query_map([since], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Downloaded or imported files whose loudness hasn't been measured yet.
pub fn unmeasured_files(conn: &Connection, limit: u32) -> Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, COALESCE(download_path, local_path) FROM tracks
          WHERE loudness_db IS NULL AND COALESCE(download_path, local_path) IS NOT NULL
          LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// One listening event (see `docs/specs/player-queue.md`, "Historial de escuchas").
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Play {
    pub track: Track,
    pub played_ms: u64,
    pub skipped: bool,
    /// JSON of the `PlayContext`.
    pub context: Option<String>,
    pub played_at: i64,
}

/// Records a play: ensures the track exists, appends to `plays` and updates counters.
pub fn record_play(conn: &mut Connection, play: &Play) -> Result<()> {
    upsert_tracks(conn, std::slice::from_ref(&play.track))?;
    let tx = conn.transaction()?;
    tx.prepare_cached(
        "INSERT INTO plays (track_id, played_at, played_ms, skipped, context) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?
    .execute((
        &play.track.video_id,
        play.played_at,
        play.played_ms as i64,
        play.skipped,
        &play.context,
    ))?;
    let sql = if play.skipped {
        "UPDATE tracks SET skip_count = skip_count + 1 WHERE id = ?1"
    } else {
        "UPDATE tracks SET play_count = play_count + 1, last_played_at = ?2 WHERE id = ?1"
    };
    if play.skipped {
        tx.execute(sql, [&play.track.video_id])?;
    } else {
        tx.execute(sql, (&play.track.video_id, play.played_at))?;
    }
    tx.commit()?;
    Ok(())
}

/// Parses a stored `kind` column.
pub fn kind_from_str(s: &str) -> TrackKind {
    match s {
        "song" => TrackKind::Song,
        "local" => TrackKind::Local,
        _ => TrackKind::Video,
    }
}

#[cfg(test)]
mod tests {
    use sonora_common::{AlbumRef, ArtistRef};

    use super::*;
    use crate::Database;

    fn track(id: &str) -> Track {
        Track {
            video_id: id.into(),
            title: format!("Song {id}"),
            artists: vec![
                ArtistRef {
                    id: Some("UC1".into()),
                    name: "Artist".into(),
                },
                ArtistRef {
                    id: None,
                    name: "Guest".into(),
                },
            ],
            album: Some(AlbumRef {
                id: Some("MPRE1".into()),
                title: "Album".into(),
            }),
            duration_ms: Some(180_000),
            thumbnail: None,
            explicit: true,
            kind: TrackKind::Song,
            year: Some(2020),
        }
    }

    fn db() -> (tempfile::TempDir, Database) {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        (dir, db)
    }

    #[test]
    fn loudness_per_track_and_album() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::Database::open(&dir.path().join("sonora.db")).unwrap();
        let mk = |id: &str| Track {
            video_id: id.into(),
            title: id.into(),
            artists: vec![],
            album: Some(AlbumRef {
                id: Some("MPRE1".into()),
                title: "A".into(),
            }),
            duration_ms: None,
            thumbnail: None,
            explicit: false,
            kind: TrackKind::Song,
            year: None,
        };
        db.write_blocking(move |c| {
            upsert_tracks(c, &[mk("a"), mk("b"), mk("c")])?;
            set_loudness(c, "a", -10.0)?;
            set_loudness(c, "b", -16.0)
        })
        .unwrap();
        assert_eq!(
            db.read(|c| loudness(c, "a")).unwrap(),
            (Some(-10.0), Some(-13.0))
        );
        assert_eq!(db.read(|c| loudness(c, "c")).unwrap(), (None, Some(-13.0)));
        assert_eq!(db.read(|c| loudness(c, "zzz")).unwrap(), (None, None));
    }

    #[test]
    fn upsert_is_idempotent_and_links_artists() {
        let (_d, db) = db();
        db.write_blocking(|c| upsert_tracks(c, &[track("a"), track("a"), track("b")]))
            .unwrap();
        let (tracks, links, artists): (i64, i64, i64) = db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT (SELECT count(*) FROM tracks), (SELECT count(*) FROM track_artists),
                            (SELECT count(*) FROM artists)",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?)
            })
            .unwrap();
        assert_eq!((tracks, links, artists), (2, 2, 1));
        let names: String = db
            .read(|c| {
                Ok(
                    c.query_row("SELECT artist_names FROM tracks WHERE id='a'", [], |r| {
                        r.get(0)
                    })?,
                )
            })
            .unwrap();
        assert_eq!(names, "Artist, Guest");
    }

    #[test]
    fn plays_update_counters() {
        let (_d, db) = db();
        let play = |skipped| Play {
            track: track("a"),
            played_ms: if skipped { 5_000 } else { 120_000 },
            skipped,
            context: Some(r#"{"kind":"liked"}"#.into()),
            played_at: 1_000,
        };
        db.write_blocking(move |c| {
            record_play(c, &play(false))?;
            record_play(c, &play(false))?;
            record_play(c, &play(true))
        })
        .unwrap();
        let (plays, count, skips, last): (i64, i64, i64, i64) = db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT (SELECT count(*) FROM plays), play_count, skip_count, last_played_at
                     FROM tracks WHERE id = 'a'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )?)
            })
            .unwrap();
        assert_eq!((plays, count, skips, last), (3, 2, 1, 1_000));
    }

    #[test]
    fn upsert_keeps_user_data() {
        let (_d, db) = db();
        db.write_blocking(|c| {
            upsert_tracks(c, &[track("a")])?;
            c.execute(
                "UPDATE tracks SET liked_at = 5, download_path = 'x.m4a' WHERE id = 'a'",
                [],
            )?;
            upsert_tracks(c, &[track("a")])
        })
        .unwrap();
        assert_eq!(
            db.read(|c| local_file(c, "a")).unwrap().as_deref(),
            Some("x.m4a")
        );
        let liked: Option<i64> = db
            .read(
                |c| Ok(c.query_row("SELECT liked_at FROM tracks WHERE id='a'", [], |r| r.get(0))?),
            )
            .unwrap();
        assert_eq!(liked, Some(5));
    }
}
