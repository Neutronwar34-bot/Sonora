//! Local side of the cloud sync (migration 010): which local playlist is
//! which cloud playlist, and plays not uploaded yet.

use rusqlite::{Connection, OptionalExtension};
use sonora_common::Track;

use crate::Result;

/// A local playlist linked to the cloud.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudLink {
    pub local_id: String,
    pub cloud_id: String,
    /// Cloud user id of the owner; `None` = this account.
    pub owner: Option<String>,
}

pub fn links(conn: &Connection) -> Result<Vec<CloudLink>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, cloud_id, cloud_owner FROM playlists WHERE cloud_id IS NOT NULL",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(CloudLink {
            local_id: r.get(0)?,
            cloud_id: r.get(1)?,
            owner: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn find(conn: &Connection, cloud_id: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT id FROM playlists WHERE cloud_id = ?1")?
        .query_row([cloud_id], |r| r.get(0))
        .optional()?)
}

pub fn link(
    conn: &Connection,
    local_id: &str,
    cloud_id: &str,
    owner: Option<&str>,
    owner_name: Option<&str>,
) -> Result<()> {
    conn.prepare_cached(
        "UPDATE playlists SET cloud_id = ?2, cloud_owner = ?3, cloud_owner_name = ?4 WHERE id = ?1",
    )?
    .execute((local_id, cloud_id, owner, owner_name))?;
    Ok(())
}

pub fn unlink(conn: &Connection, local_id: &str) -> Result<()> {
    conn.prepare_cached(
        "UPDATE playlists SET cloud_id = NULL, cloud_owner = NULL, cloud_owner_name = NULL WHERE id = ?1",
    )?
    .execute([local_id])?;
    Ok(())
}

/// A play to upload.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayRow {
    pub track: Track,
    pub played_at: i64,
    pub played_ms: u64,
}

/// Plays (not skips) after `since` (Unix seconds), oldest first.
pub fn plays_after(conn: &Connection, since: i64, limit: u32) -> Result<Vec<PlayRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT p.track_id, p.played_at, p.played_ms FROM plays p
          WHERE p.played_at > ?1 AND p.skipped = 0
          ORDER BY p.played_at LIMIT ?2",
    )?;
    let rows: Vec<(String, i64, i64)> = stmt
        .query_map((since, limit), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for (id, played_at, ms) in rows {
        if let Some(track) = crate::tracks::get(conn, &id)? {
            out.push(PlayRow {
                track,
                played_at,
                played_ms: ms.max(0) as u64,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[test]
    fn playlists_link_and_unlink() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            let p = crate::playlists::create(c, "Para ti", None)?;
            link(c, &p, "cloud-1", Some("friend"), Some("Luna"))?;
            assert_eq!(find(c, "cloud-1")?.as_deref(), Some(p.as_str()));
            let l = links(c)?;
            assert_eq!(l[0].owner.as_deref(), Some("friend"));
            unlink(c, &p)?;
            assert!(links(c)?.is_empty());
            Ok(())
        })
        .unwrap();
    }
}
