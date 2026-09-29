//! Storage of the two-way mirror (migration 009): the state after the last
//! sync, and track ids translated between Sonora and a remote service using
//! the decisions of `sync_matches` in either direction.

use rusqlite::{Connection, OptionalExtension};
use sonora_common::cache::unix_now;

use crate::Result;

/// The local library in `sync_matches`.
const LIBRARY: &str = "sonora";

pub fn get(conn: &Connection, kind: &str, key: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT data FROM mirror_state WHERE kind = ?1 AND key = ?2")?
        .query_row((kind, key), |r| r.get(0))
        .optional()?)
}

pub fn set(conn: &Connection, kind: &str, key: &str, data: &str) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO mirror_state (kind, key, data, updated_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(kind, key) DO UPDATE SET data = excluded.data, updated_at = excluded.updated_at",
    )?
    .execute((kind, key, data, unix_now()))?;
    Ok(())
}

pub fn remove(conn: &Connection, kind: &str, key: &str) -> Result<()> {
    conn.prepare_cached("DELETE FROM mirror_state WHERE kind = ?1 AND key = ?2")?
        .execute((kind, key))?;
    Ok(())
}

/// Keys stored for `kind` (the local playlists that were mirrored).
pub fn keys(conn: &Connection, kind: &str) -> Result<Vec<String>> {
    Ok(conn
        .prepare_cached("SELECT key FROM mirror_state WHERE kind = ?1")?
        .query_map([kind], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// The library track (video id) a remote track became, from an import
/// decision or, the other way, from an export decision.
pub fn local_for(conn: &Connection, provider: &str, remote_id: &str) -> Result<Option<String>> {
    let direct: Option<Option<String>> = conn
        .prepare_cached(
            "SELECT target_id FROM sync_matches
              WHERE source_provider = ?1 AND source_id = ?2 AND target_provider = ?3",
        )?
        .query_row((provider, remote_id, LIBRARY), |r| r.get(0))
        .optional()?;
    if let Some(found) = direct {
        return Ok(found);
    }
    Ok(conn
        .prepare_cached(
            "SELECT source_id FROM sync_matches
              WHERE source_provider = ?1 AND target_provider = ?2 AND target_id = ?3
              ORDER BY manual DESC, decided_at DESC LIMIT 1",
        )?
        .query_row((LIBRARY, provider, remote_id), |r| r.get(0))
        .optional()?)
}

/// When `remote_id` was last searched without finding an equivalent, if
/// that is the stored decision.
pub fn missed_at(conn: &Connection, provider: &str, remote_id: &str) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached(
            "SELECT decided_at FROM sync_matches
              WHERE source_provider = ?1 AND source_id = ?2 AND target_provider = ?3
                AND target_id IS NULL",
        )?
        .query_row((provider, remote_id, LIBRARY), |r| r.get(0))
        .optional()?)
}

/// The remote track a library track became (export decision) or came from
/// (import decision).
pub fn remote_for(conn: &Connection, provider: &str, video_id: &str) -> Result<Option<String>> {
    let direct: Option<Option<String>> = conn
        .prepare_cached(
            "SELECT target_id FROM sync_matches
              WHERE source_provider = ?1 AND source_id = ?2 AND target_provider = ?3",
        )?
        .query_row((LIBRARY, video_id, provider), |r| r.get(0))
        .optional()?;
    if let Some(found) = direct {
        return Ok(found);
    }
    Ok(conn
        .prepare_cached(
            "SELECT source_id FROM sync_matches
              WHERE source_provider = ?1 AND target_provider = ?2 AND target_id = ?3
              ORDER BY manual DESC, decided_at DESC LIMIT 1",
        )?
        .query_row((provider, LIBRARY, video_id), |r| r.get(0))
        .optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;
    use crate::sync_store::{StoredMatch, save_match};

    #[test]
    fn ids_translate_both_ways_and_state_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            let m = |id: &str| StoredMatch {
                target_id: Some(id.into()),
                score: Some(0.95),
                manual: false,
            };
            // Imported from Spotify: sp1 → vid1. Exported to Spotify: vid2 → sp2.
            save_match(c, "spotify", "sp1", "sonora", &m("vid1"))?;
            save_match(c, "sonora", "vid2", "spotify", &m("sp2"))?;
            assert_eq!(local_for(c, "spotify", "sp1")?.as_deref(), Some("vid1"));
            assert_eq!(local_for(c, "spotify", "sp2")?.as_deref(), Some("vid2"));
            assert_eq!(remote_for(c, "spotify", "vid2")?.as_deref(), Some("sp2"));
            assert_eq!(remote_for(c, "spotify", "vid1")?.as_deref(), Some("sp1"));
            assert_eq!(remote_for(c, "spotify", "nope")?, None);

            set(c, "playlist", "pl1", "[1]")?;
            set(c, "playlist", "pl1", "[2]")?;
            assert_eq!(get(c, "playlist", "pl1")?.as_deref(), Some("[2]"));
            assert_eq!(keys(c, "playlist")?, ["pl1"]);
            remove(c, "playlist", "pl1")?;
            assert_eq!(get(c, "playlist", "pl1")?, None);
            Ok(())
        })
        .unwrap();
    }
}
