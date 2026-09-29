//! Where library items come from (docs/specs/base-platform.md, "Library
//! sources"): Sonora, YouTube Music or Spotify, several at once. Likes,
//! saved albums and followed artists exist while they have an origin, so
//! each platform's library stays whole inside Sonora and the views can show
//! all of it or one platform only.

use rusqlite::Connection;

use crate::Result;

pub const SONORA: &str = "sonora";
pub const YTM: &str = "ytm";
pub const SPOTIFY: &str = "spotify";

pub const LIKE: &str = "like";
pub const ALBUM: &str = "album";
pub const ARTIST: &str = "artist";
pub const PLAYLIST: &str = "playlist";

pub fn add(conn: &Connection, kind: &str, id: &str, origin: &str) -> Result<()> {
    conn.prepare_cached(
        "INSERT OR IGNORE INTO library_origins (kind, id, origin) VALUES (?1, ?2, ?3)",
    )?
    .execute((kind, id, origin))?;
    Ok(())
}

/// Removes one origin; returns how many the item still has.
pub fn remove(conn: &Connection, kind: &str, id: &str, origin: &str) -> Result<usize> {
    conn.prepare_cached("DELETE FROM library_origins WHERE kind = ?1 AND id = ?2 AND origin = ?3")?
        .execute((kind, id, origin))?;
    Ok(of(conn, kind, id)?.len())
}

pub fn clear(conn: &Connection, kind: &str, id: &str) -> Result<()> {
    conn.prepare_cached("DELETE FROM library_origins WHERE kind = ?1 AND id = ?2")?
        .execute((kind, id))?;
    Ok(())
}

/// The origins of one item.
pub fn of(conn: &Connection, kind: &str, id: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT origin FROM library_origins WHERE kind = ?1 AND id = ?2 ORDER BY origin",
    )?;
    let rows = stmt.query_map((kind, id), |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Ids of the items of `kind` that come from `origin`.
pub fn ids(conn: &Connection, kind: &str, origin: &str) -> Result<Vec<String>> {
    let mut stmt =
        conn.prepare_cached("SELECT id FROM library_origins WHERE kind = ?1 AND origin = ?2")?;
    let rows = stmt.query_map((kind, origin), |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// SQL condition "the item `column` of `kind` comes from parameter `?n`".
/// `kind` is one of the constants above, never user input.
pub fn condition(kind: &str, column: &str, n: usize) -> String {
    format!(
        "EXISTS (SELECT 1 FROM library_origins o WHERE o.kind = '{kind}' AND o.id = {column} AND o.origin = ?{n})"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[test]
    fn items_keep_every_origin() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            add(c, LIKE, "a", YTM)?;
            add(c, LIKE, "a", SPOTIFY)?;
            add(c, LIKE, "a", YTM)?;
            add(c, LIKE, "b", SPOTIFY)?;
            assert_eq!(of(c, LIKE, "a")?, vec!["spotify", "ytm"]);
            let mut spotify = ids(c, LIKE, SPOTIFY)?;
            spotify.sort();
            assert_eq!(spotify, vec!["a", "b"]);
            assert_eq!(remove(c, LIKE, "a", YTM)?, 1);
            assert_eq!(remove(c, LIKE, "a", SPOTIFY)?, 0);
            clear(c, LIKE, "b")?;
            assert!(ids(c, LIKE, SPOTIFY)?.is_empty());
            Ok(())
        })
        .unwrap();
    }

    fn track(id: &str) -> sonora_common::Track {
        sonora_common::Track {
            video_id: id.to_owned(),
            title: id.to_owned(),
            artists: Vec::new(),
            album: None,
            duration_ms: None,
            thumbnail: None,
            explicit: false,
            kind: sonora_common::TrackKind::Song,
            year: None,
        }
    }

    #[test]
    fn likes_live_while_they_have_an_origin() {
        use crate::likes::{liked_ids_on, set_liked, set_liked_on};
        use crate::query::{TrackFilter, tracks_count};
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            set_liked(c, &track("own"), true)?;
            assert_eq!(of(c, LIKE, "own")?, vec![SONORA]);
            set_liked_on(c, &track("both"), YTM, true)?;
            set_liked_on(c, &track("both"), SPOTIFY, true)?;
            set_liked_on(c, &track("sp"), SPOTIFY, true)?;
            assert_eq!(liked_ids_on(c, Some(YTM))?, vec!["both"]);
            assert_eq!(liked_ids_on(c, None)?.len(), 3);
            let spotify = TrackFilter {
                liked: true,
                origin: Some(SPOTIFY.into()),
                ..TrackFilter::default()
            };
            assert_eq!(tracks_count(c, &spotify)?, 2);
            // Leaving Spotify keeps the YouTube Music like.
            assert!(set_liked_on(c, &track("both"), SPOTIFY, false)?);
            assert!(!set_liked_on(c, &track("sp"), SPOTIFY, false)?);
            assert_eq!(tracks_count(c, &spotify)?, 0);
            assert_eq!(liked_ids_on(c, None)?.len(), 2);
            // Unliking everywhere clears every origin.
            set_liked(c, &track("both"), false)?;
            assert!(of(c, LIKE, "both")?.is_empty());
            Ok(())
        })
        .unwrap();
    }
}
