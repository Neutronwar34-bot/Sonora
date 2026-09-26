//! `lyrics` table: fetched lyrics (or a remembered miss) and the user's
//! per-track offset.

use rusqlite::{Connection, OptionalExtension};
use sonora_common::cache::unix_now;

use crate::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredLyrics {
    /// `lrclib`, `ytm`, `file` or `none` (nothing found).
    pub source: String,
    pub synced: Option<String>,
    pub plain: Option<String>,
    pub credit: Option<String>,
    pub fetched_at: i64,
    pub offset_ms: i64,
}

pub fn get(conn: &Connection, track_id: &str) -> Result<Option<StoredLyrics>> {
    let mut stmt = conn.prepare_cached(
        "SELECT source, synced, plain, credit, fetched_at, offset_ms FROM lyrics
         WHERE track_id = ?1",
    )?;
    Ok(stmt
        .query_row([track_id], |r| {
            Ok(StoredLyrics {
                source: r.get(0)?,
                synced: r.get(1)?,
                plain: r.get(2)?,
                credit: r.get(3)?,
                fetched_at: r.get(4)?,
                offset_ms: r.get(5)?,
            })
        })
        .optional()?)
}

/// Stores what was found (keeps the user's offset).
pub fn put(
    conn: &Connection,
    track_id: &str,
    source: &str,
    synced: Option<&str>,
    plain: Option<&str>,
    credit: Option<&str>,
) -> Result<()> {
    let mut stmt = conn.prepare_cached(
        "INSERT INTO lyrics (track_id, source, synced, plain, credit, fetched_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(track_id) DO UPDATE SET source = excluded.source,
           synced = excluded.synced, plain = excluded.plain, credit = excluded.credit,
           fetched_at = excluded.fetched_at",
    )?;
    stmt.execute((track_id, source, synced, plain, credit, unix_now()))?;
    Ok(())
}

/// Manual sync correction for a track, clamped to ±5 s.
pub fn set_offset(conn: &Connection, track_id: &str, offset_ms: i64) -> Result<()> {
    let offset = offset_ms.clamp(-5_000, 5_000);
    let mut stmt = conn.prepare_cached(
        "INSERT INTO lyrics (track_id, source, fetched_at, offset_ms) VALUES (?1, 'none', 0, ?2)
         ON CONFLICT(track_id) DO UPDATE SET offset_ms = excluded.offset_ms",
    )?;
    stmt.execute((track_id, offset))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[test]
    fn offset_survives_refreshes() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            // An offset set before anything was fetched counts as stale ('none', 0).
            set_offset(c, "a", 9_000)?;
            put(c, "a", "lrclib", Some("[00:01.00]x"), Some("x"), None)?;
            put(c, "b", "none", None, None, None)
        })
        .unwrap();
        let a = db.read(|c| get(c, "a")).unwrap().unwrap();
        assert_eq!(a.source, "lrclib");
        assert_eq!(a.synced.as_deref(), Some("[00:01.00]x"));
        assert_eq!(a.offset_ms, 5_000);
        assert!(a.fetched_at > 0);
        let b = db.read(|c| get(c, "b")).unwrap().unwrap();
        assert_eq!((b.source.as_str(), b.plain), ("none", None));
        assert_eq!(db.read(|c| get(c, "zz")).unwrap(), None);
    }
}
