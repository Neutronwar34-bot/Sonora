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

/// One-time repair of the 2026-09-29 cloud sync bug (0.2.0/0.2.1): a failed
/// cloud insert left playlists unlinked, so each sync uploaded them again
/// and pulled the earlier upload back as a new local copy. Returns the
/// local copies made in `[from, to]` (unix seconds) that duplicate a
/// Spotify-linked playlist: same name, and every song already in it.
/// Playlists made by hand never match (no linked twin with their songs).
pub fn spotify_cloud_copies(conn: &Connection, from: i64, to: i64) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT c.id FROM playlists c
         WHERE c.remote_spotify_id IS NULL AND c.system_kind IS NULL
           AND c.smart_rules IS NULL AND c.cloud_id IS NOT NULL
           AND c.created_at BETWEEN ?1 AND ?2
           AND EXISTS (SELECT 1 FROM playlists l
                       WHERE l.name = c.name AND l.remote_spotify_id IS NOT NULL)
           AND NOT EXISTS (
             SELECT i.track_id FROM playlist_items i WHERE i.playlist_id = c.id
             EXCEPT
             SELECT j.track_id FROM playlist_items j JOIN playlists l ON l.id = j.playlist_id
             WHERE l.name = c.name AND l.remote_spotify_id IS NOT NULL)",
    )?;
    let ids = stmt.query_map((from, to), |r| r.get(0))?;
    Ok(ids.collect::<rusqlite::Result<Vec<String>>>()?)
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

    #[test]
    fn finds_only_cloud_copies_of_spotify_playlists() {
        use crate::playlists::{RemoteService, add_items, create, set_remote_id};
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        let t = |id: &str| Track {
            video_id: id.into(),
            title: id.into(),
            artists: vec![],
            album: None,
            duration_ms: None,
            thumbnail: None,
            explicit: false,
            kind: sonora_common::TrackKind::Song,
            year: None,
        };
        db.write_blocking(move |c| {
            let original = create(c, "Rap", None)?;
            set_remote_id(c, &original, RemoteService::Spotify, "sp1")?;
            add_items(c, &original, &[t("a"), t("b")], None)?;
            let empty_copy = create(c, "Rap", None)?;
            link(c, &empty_copy, "c1", None, None)?;
            let full_copy = create(c, "Rap", None)?;
            link(c, &full_copy, "c2", None, None)?;
            add_items(c, &full_copy, &[t("b"), t("a")], None)?;
            // Same name but a song the original lacks: made by hand, kept.
            let edited = create(c, "Rap", None)?;
            link(c, &edited, "c3", None, None)?;
            add_items(c, &edited, &[t("a"), t("z")], None)?;
            // No Spotify twin: kept.
            let own = create(c, "Mía", None)?;
            link(c, &own, "c4", None, None)?;
            let mut found = spotify_cloud_copies(c, 0, i64::MAX)?;
            found.sort();
            let mut want = vec![empty_copy, full_copy];
            want.sort();
            assert_eq!(found, want);
            // Outside the window: nothing.
            assert!(spotify_cloud_copies(c, 0, 1)?.is_empty());
            Ok(())
        })
        .unwrap();
    }
}
