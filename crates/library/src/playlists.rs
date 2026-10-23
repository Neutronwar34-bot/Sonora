//! Local playlists. Item order uses a fractional index: moving an item is one
//! `UPDATE` to the midpoint of its new neighbours; when gaps get too small
//! (< 1e-9) the playlist is renumbered.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use sonora_common::Track;
use sonora_common::cache::unix_now;
use specta::Type;

use crate::search::{TRACK_COLUMNS, track_from_row};
use crate::tracks::upsert_tracks;
use crate::{Error, Result};

const MIN_GAP: f64 = 1e-9;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlaylistInfo {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// Custom cover file (absolute path), if any.
    pub cover_path: Option<String>,
    /// Thumbnail of the first track, used when there is no custom cover.
    pub thumb_url: Option<String>,
    pub pinned: bool,
    pub track_count: u32,
    pub duration_ms: u64,
    pub remote_ytm_id: Option<String>,
    /// New items are downloaded automatically.
    pub keep_downloaded: bool,
    /// Generated playlist (`daily_mix:<n>`, `discover_weekly`, `release_radar`):
    /// read-only, replaced when regenerated.
    pub system: Option<String>,
    /// Sidebar folder, if any.
    pub folder_id: Option<String>,
    /// Rules of a smart playlist (its tracks are computed, not stored).
    pub smart: Option<crate::smart::SmartRules>,
    /// Where it lives: `ytm` / `spotify` when linked there (or waiting to be
    /// uploaded), `sonora` when only here.
    pub origins: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A sidebar folder of playlists.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlaylistFolder {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlaylistItem {
    pub item_id: i64,
    pub track: Track,
    pub added_at: i64,
}

/// Random UUID v4 string (no external crate: `RandomState` is seeded by the OS).
pub fn new_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let half = |salt: u64| {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(nanos);
        h.write_u64(n);
        h.write_u64(salt);
        h.finish()
    };
    let (a, b) = (half(1), half(2));
    let b = (b & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000; // variant 10xx
    let a = (a & 0xffff_ffff_ffff_0fff) | 0x0000_0000_0000_4000; // version 4
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xffff,
        b >> 48,
        b & 0xffff_ffff_ffff
    )
}

const INFO_SQL: &str = "SELECT p.id, p.name, p.description, p.cover_path,
       (SELECT t.thumb_url FROM playlist_items i JOIN tracks t ON t.id = i.track_id
         WHERE i.playlist_id = p.id AND t.thumb_url IS NOT NULL ORDER BY i.position LIMIT 1),
       p.pinned,
       (SELECT count(*) FROM playlist_items i WHERE i.playlist_id = p.id),
       (SELECT coalesce(sum(t.duration_ms), 0) FROM playlist_items i
          JOIN tracks t ON t.id = i.track_id WHERE i.playlist_id = p.id),
       p.remote_ytm_id, p.created_at, p.updated_at, p.keep_downloaded, p.system_kind,
       p.folder_id, p.smart_rules, p.remote_spotify_id,
       (SELECT group_concat(o.origin) FROM library_origins o
         WHERE o.kind = 'playlist' AND o.id = p.id)
  FROM playlists p";

/// `origins` of a playlist from its remote ids and upload targets.
fn playlist_origins(ytm: bool, spotify: bool, targets: Option<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let targets = targets.unwrap_or_default();
    let targets: Vec<&str> = targets.split(',').filter(|t| !t.is_empty()).collect();
    for (origin, linked) in [
        (crate::origins::YTM, ytm),
        (crate::origins::SPOTIFY, spotify),
    ] {
        if linked || targets.contains(&origin) {
            out.push(origin.to_owned());
        }
    }
    if out.is_empty() {
        out.push(crate::origins::SONORA.to_owned());
    }
    out
}

fn info_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<PlaylistInfo> {
    Ok(PlaylistInfo {
        id: r.get(0)?,
        name: r.get(1)?,
        description: r.get(2)?,
        cover_path: r.get(3)?,
        thumb_url: r.get(4)?,
        pinned: r.get(5)?,
        track_count: r.get(6)?,
        duration_ms: r.get::<_, i64>(7)? as u64,
        remote_ytm_id: r.get(8)?,
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
        keep_downloaded: r.get(11)?,
        system: r.get(12)?,
        folder_id: r.get(13)?,
        smart: r
            .get::<_, Option<String>>(14)?
            .and_then(|j| serde_json::from_str(&j).ok()),
        origins: playlist_origins(
            r.get::<_, Option<String>>(8)?.is_some(),
            r.get::<_, Option<String>>(15)?.is_some(),
            r.get(16)?,
        ),
    })
}

/// Fills count, duration and thumbnail of a smart playlist from its rules.
fn with_smart_summary(conn: &Connection, mut info: PlaylistInfo) -> PlaylistInfo {
    if let Some(rules) = &info.smart {
        if let Ok((n, ms)) = crate::smart::summary(conn, rules) {
            info.track_count = n;
            info.duration_ms = ms;
        }
        info.thumb_url = crate::smart::tracks(conn, rules, 0, 1)
            .ok()
            .and_then(|t| t.into_iter().next())
            .and_then(|t| t.thumbnail.map(|th| th.url));
    }
    info
}

/// Playlists Spotify makes for the listener (Daily Mix, Discover Weekly,
/// Release Radar...: ids starting with `37i9`), as brought by the mirror.
/// Playlists with the same name, made more than once (crossed syncs made
/// several copies of hundreds of them on 2026-10-13): the one kept (most
/// songs, linked first, oldest) and its copies. Copies linked to another
/// Spotify or YouTube Music playlist than the kept one are real, different
/// playlists and never count as copies.
#[derive(Debug, Clone, PartialEq, serde::Serialize, specta::Type)]
pub struct DuplicateGroup {
    pub name: String,
    pub keep_id: String,
    pub keep_count: u32,
    /// (id, songs) of each copy.
    pub copies: Vec<(String, u32)>,
}

struct Candidate {
    id: String,
    name: String,
    spotify: Option<String>,
    ytm: Option<String>,
    created: i64,
    count: u32,
}

pub fn duplicate_groups(conn: &Connection) -> Result<Vec<DuplicateGroup>> {
    let mut stmt = conn.prepare(
        "SELECT p.id, p.name, p.remote_spotify_id, p.remote_ytm_id, p.created_at,
                (SELECT COUNT(*) FROM playlist_items i WHERE i.playlist_id = p.id)
           FROM playlists p
          WHERE p.system_kind IS NULL AND p.smart_rules IS NULL AND p.cloud_owner IS NULL",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Candidate {
            id: r.get(0)?,
            name: r.get(1)?,
            spotify: r.get(2)?,
            ytm: r.get(3)?,
            created: r.get(4)?,
            count: r.get(5)?,
        })
    })?;
    let mut by_name: std::collections::BTreeMap<String, Vec<Candidate>> = Default::default();
    for c in rows {
        let c = c?;
        by_name
            .entry(c.name.trim().to_lowercase())
            .or_default()
            .push(c);
    }
    let mut out = Vec::new();
    for (_, mut group) in by_name {
        if group.len() < 2 {
            continue;
        }
        let linked = |c: &Candidate| u8::from(c.spotify.is_some() || c.ytm.is_some());
        group.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then(linked(b).cmp(&linked(a)))
                .then(a.created.cmp(&b.created))
        });
        let keep = group.remove(0);
        let differs = |mine: &Option<String>, theirs: &Option<String>| matches!((mine, theirs), (Some(a), Some(b)) if a != b);
        let copies: Vec<(String, u32)> = group
            .into_iter()
            .filter(|c| !differs(&keep.spotify, &c.spotify) && !differs(&keep.ytm, &c.ytm))
            .map(|c| (c.id, c.count))
            .collect();
        if !copies.is_empty() {
            out.push(DuplicateGroup {
                name: keep.name,
                keep_id: keep.id,
                keep_count: keep.count,
                copies,
            });
        }
    }
    Ok(out)
}

/// Joins the copies into `keep`: their songs it lacks go to its end, a
/// Spotify or YouTube Music link it lacks moves to it, and the copies are
/// removed from the library. Returns the cloud ids of the removed copies.
pub fn merge_duplicates(
    conn: &mut Connection,
    keep: &str,
    copies: &[String],
) -> Result<Vec<String>> {
    let mut cloud_ids = Vec::new();
    for copy in copies {
        if copy == keep {
            continue;
        }
        let have: std::collections::HashSet<String> = all_tracks(conn, keep)?
            .into_iter()
            .map(|t| t.video_id)
            .collect();
        let missing: Vec<Track> = all_tracks(conn, copy)?
            .into_iter()
            .filter(|t| !have.contains(&t.video_id))
            .collect();
        if !missing.is_empty() {
            add_items(conn, keep, &missing, None)?;
        }
        let (spotify, ytm, cloud): (Option<String>, Option<String>, Option<String>) = conn
            .query_row(
                "SELECT remote_spotify_id, remote_ytm_id, cloud_id FROM playlists WHERE id = ?1",
                [copy],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .unwrap_or_default();
        delete(conn, copy)?;
        conn.execute(
            "UPDATE playlists SET remote_spotify_id = COALESCE(remote_spotify_id, ?2),
                                  remote_ytm_id = COALESCE(remote_ytm_id, ?3)
              WHERE id = ?1",
            (keep, spotify, ytm),
        )?;
        cloud_ids.extend(cloud);
    }
    Ok(cloud_ids)
}

/// Local playlists linked to Spotify, by Spotify id (one per id: the one
/// with the most songs when copies exist).
pub fn by_spotify_id(conn: &Connection) -> Result<std::collections::HashMap<String, String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT p.remote_spotify_id, p.id FROM playlists p
          WHERE p.remote_spotify_id IS NOT NULL AND p.system_kind IS NULL
          ORDER BY (SELECT COUNT(*) FROM playlist_items i WHERE i.playlist_id = p.id) ASC",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    // Later rows (more songs) replace earlier ones.
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn spotify_made(conn: &Connection) -> Result<Vec<PlaylistInfo>> {
    let sql = format!(
        "{INFO_SQL} WHERE p.system_kind IS NULL AND p.remote_spotify_id LIKE '37i9%' ORDER BY p.name"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([], info_from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Something the listener played from: a playlist, an album, an artist or
/// a DJ session, with the cover of the last song played from it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, specta::Type)]
pub struct RecentContext {
    /// `playlist`, `album`, `artist` or `dj`.
    pub kind: String,
    pub id: String,
    pub name: String,
    pub thumb_url: Option<String>,
    pub played_at: i64,
}

/// Playlists that already have every one of `track_ids` (the add-to-playlist
/// picker marks them, like Spotify).
pub fn containing(conn: &Connection, track_ids: &[String]) -> Result<Vec<String>> {
    if track_ids.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; track_ids.len()].join(",");
    let sql = format!(
        "SELECT playlist_id FROM playlist_items WHERE track_id IN ({marks})
          GROUP BY playlist_id HAVING COUNT(DISTINCT track_id) = {}",
        track_ids.len()
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(track_ids), |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<String>>>()?)
}

/// What the listener played from most recently, newest first: only what
/// they really played (the plays' context), never what a sync loaded.
pub fn recent_contexts(conn: &Connection, limit: u32) -> Result<Vec<RecentContext>> {
    let mut stmt = conn.prepare_cached(
        "SELECT json_extract(p.context, '$.kind') AS k,
                coalesce(json_extract(p.context, '$.id'), json_extract(p.context, '$.seed')) AS cid,
                coalesce(json_extract(p.context, '$.name'), json_extract(p.context, '$.title'),
                         json_extract(p.context, '$.seed')) AS name,
                max(p.played_at) AS at,
                t.thumb_url
           FROM plays p
           JOIN tracks t ON t.id = p.track_id
          WHERE json_extract(p.context, '$.kind') IN ('playlist', 'album', 'artist')
             OR (json_extract(p.context, '$.kind') = 'radio'
                 AND json_extract(p.context, '$.seed') LIKE 'DJ · %')
          GROUP BY k, cid
          ORDER BY at DESC
          LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], |r| {
        let kind: String = r.get(0)?;
        Ok(RecentContext {
            kind: if kind == "radio" { "dj".into() } else { kind },
            id: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
            name: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
            played_at: r.get(3)?,
            thumb_url: r.get(4)?,
        })
    })?;
    Ok(rows
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter(|c| !c.id.is_empty())
        .collect())
}

/// Ids of the playlists played most recently, newest first (from the plays'
/// context, so playlists the sync keeps updating don't jump ahead).
pub fn recently_played(conn: &Connection, limit: u32) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT p.id FROM (
           SELECT json_extract(context, '$.id') AS id, max(played_at) AS at
             FROM plays
            WHERE context LIKE '{\"kind\":\"playlist\"%'
            GROUP BY 1
         ) r
         JOIN playlists p ON p.id = r.id
        ORDER BY r.at DESC
        LIMIT ?1",
    )?;
    let ids = stmt.query_map([limit], |r| r.get(0))?;
    Ok(ids.collect::<rusqlite::Result<Vec<String>>>()?)
}

/// The user's playlists in sidebar order (pinned first); generated ones aside.
pub fn list(conn: &Connection) -> Result<Vec<PlaylistInfo>> {
    let sql = format!("{INFO_SQL} WHERE p.system_kind IS NULL ORDER BY p.pinned DESC, p.position");
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([], info_from_row)?;
    let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows
        .into_iter()
        .map(|p| with_smart_summary(conn, p))
        .collect())
}

pub fn get(conn: &Connection, id: &str) -> Result<Option<PlaylistInfo>> {
    let sql = format!("{INFO_SQL} WHERE p.id = ?1");
    Ok(conn
        .prepare_cached(&sql)?
        .query_row([id], info_from_row)
        .optional()?
        .map(|p| with_smart_summary(conn, p)))
}

fn exists(tx: &Connection, id: &str) -> Result<()> {
    let found = tx
        .prepare_cached("SELECT 1 FROM playlists WHERE id = ?1")?
        .query_row([id], |_| Ok(()))
        .optional()?;
    found.ok_or_else(|| Error::Other(format!("playlist {id} not found")))
}

fn smart_rules(conn: &Connection, id: &str) -> Result<Option<crate::smart::SmartRules>> {
    let json: Option<Option<String>> = conn
        .prepare_cached("SELECT smart_rules FROM playlists WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?;
    Ok(json.flatten().and_then(|j| serde_json::from_str(&j).ok()))
}

/// Tracks of a smart playlist can't be added, removed or moved by hand.
fn items_editable(conn: &Connection, id: &str) -> Result<()> {
    editable(conn, id)?;
    if smart_rules(conn, id)?.is_some() {
        return Err(Error::Other(format!("playlist {id} is smart")));
    }
    Ok(())
}

/// Creates a smart playlist at the end of the sidebar.
pub fn create_smart(
    conn: &Connection,
    name: &str,
    rules: &crate::smart::SmartRules,
) -> Result<String> {
    crate::smart::validate(rules)?;
    let id = create(conn, name, None)?;
    set_smart(conn, &id, rules)?;
    Ok(id)
}

/// Replaces the rules of a smart playlist.
pub fn set_smart(conn: &Connection, id: &str, rules: &crate::smart::SmartRules) -> Result<()> {
    editable(conn, id)?;
    crate::smart::validate(rules)?;
    conn.prepare_cached("UPDATE playlists SET smart_rules = ?2 WHERE id = ?1")?
        .execute((id, serde_json::to_string(rules)?))?;
    touch(conn, id)
}

/// Folders in sidebar order.
pub fn folders(conn: &Connection) -> Result<Vec<PlaylistFolder>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, parent_id FROM playlist_folders ORDER BY position, name COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(PlaylistFolder {
            id: r.get(0)?,
            name: r.get(1)?,
            parent_id: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn folder_exists(conn: &Connection, id: &str) -> Result<()> {
    conn.prepare_cached("SELECT 1 FROM playlist_folders WHERE id = ?1")?
        .query_row([id], |_| Ok(()))
        .optional()?
        .ok_or_else(|| Error::Other(format!("folder {id} not found")))
}

/// Creates a folder at the end of the sidebar and returns its id.
pub fn create_folder(conn: &Connection, name: &str, parent: Option<&str>) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::Other("folder name is empty".into()));
    }
    if let Some(p) = parent {
        folder_exists(conn, p)?;
    }
    let id = new_id();
    conn.prepare_cached(
        "INSERT INTO playlist_folders (id, name, parent_id, position)
         VALUES (?1, ?2, ?3, coalesce((SELECT max(position) FROM playlist_folders), 0) + 1)",
    )?
    .execute((&id, name, parent))?;
    Ok(id)
}

pub fn rename_folder(conn: &Connection, id: &str, name: &str) -> Result<()> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::Other("folder name is empty".into()));
    }
    folder_exists(conn, id)?;
    conn.prepare_cached("UPDATE playlist_folders SET name = ?2 WHERE id = ?1")?
        .execute((id, name))?;
    Ok(())
}

/// Deletes a folder; its playlists and subfolders move up to its parent.
pub fn delete_folder(conn: &mut Connection, id: &str) -> Result<()> {
    let tx = conn.transaction()?;
    let parent: Option<String> = tx
        .prepare_cached("SELECT parent_id FROM playlist_folders WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| Error::Other(format!("folder {id} not found")))?;
    tx.execute(
        "UPDATE playlists SET folder_id = ?2 WHERE folder_id = ?1",
        (id, &parent),
    )?;
    tx.execute(
        "UPDATE playlist_folders SET parent_id = ?2 WHERE parent_id = ?1",
        (id, &parent),
    )?;
    tx.execute("DELETE FROM playlist_folders WHERE id = ?1", [id])?;
    tx.commit()?;
    Ok(())
}

/// Puts a playlist in a folder (`None`: top level).
pub fn set_folder(conn: &Connection, playlist: &str, folder: Option<&str>) -> Result<()> {
    exists(conn, playlist)?;
    if let Some(f) = folder {
        folder_exists(conn, f)?;
    }
    conn.prepare_cached("UPDATE playlists SET folder_id = ?2 WHERE id = ?1")?
        .execute((playlist, folder))?;
    Ok(())
}

/// Generated playlists can't be edited (only copied).
fn editable(tx: &Connection, id: &str) -> Result<()> {
    let kind: Option<Option<String>> = tx
        .prepare_cached("SELECT system_kind FROM playlists WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?;
    match kind {
        None => Err(Error::Other(format!("playlist {id} not found"))),
        Some(Some(_)) => Err(Error::Other(format!("playlist {id} is read-only"))),
        Some(None) => Ok(()),
    }
}

/// Generated playlists (mixes, discovery, radar), in kind order.
pub fn list_system(conn: &Connection) -> Result<Vec<PlaylistInfo>> {
    let sql = format!("{INFO_SQL} WHERE p.system_kind IS NOT NULL ORDER BY p.system_kind");
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([], info_from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Creates or replaces the generated playlist `kind` with `tracks`.
pub fn upsert_system(
    conn: &mut Connection,
    kind: &str,
    name: &str,
    description: Option<&str>,
    tracks: &[Track],
) -> Result<String> {
    // What the listener hid never comes back in a generated playlist.
    let kept = crate::hidden::get(conn)?.filter(tracks.to_vec());
    let tracks = kept.as_slice();
    upsert_tracks(conn, tracks)?;
    let tx = conn.transaction()?;
    let now = unix_now();
    let existing: Option<String> = tx
        .prepare_cached("SELECT id FROM playlists WHERE system_kind = ?1")?
        .query_row([kind], |r| r.get(0))
        .optional()?;
    let id = match existing {
        Some(id) => {
            tx.execute(
                "UPDATE playlists SET name = ?2, description = ?3, updated_at = ?4 WHERE id = ?1",
                (&id, name, description, now),
            )?;
            tx.execute("DELETE FROM playlist_items WHERE playlist_id = ?1", [&id])?;
            id
        }
        None => {
            let id = new_id();
            tx.execute(
                "INSERT INTO playlists (id, name, description, position, system_kind,
                                        created_at, updated_at)
                 VALUES (?1, ?2, ?3, -1, ?4, ?5, ?5)",
                (&id, name, description, kind, now),
            )?;
            id
        }
    };
    {
        let mut insert = tx.prepare_cached(
            "INSERT INTO playlist_items (playlist_id, track_id, position, added_at)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (i, t) in tracks.iter().enumerate() {
            insert.execute((&id, &t.video_id, (i + 1) as f64, now))?;
        }
    }
    tx.commit()?;
    Ok(id)
}

/// Spotify's own "Discover Weekly" as brought by the mirror (its ids start
/// with `37i9dQZEVXc`), the most recently refreshed if several are followed:
/// (id, updated_at).
pub fn spotify_discover_weekly(conn: &Connection) -> Result<Option<(String, i64)>> {
    Ok(conn
        .prepare_cached(
            "SELECT id, updated_at FROM playlists
             WHERE remote_spotify_id LIKE '37i9dQZEVXc%'
               AND (lower(name) LIKE '%discover weekly%' OR lower(name) LIKE '%descubrimiento semanal%')
             ORDER BY updated_at DESC LIMIT 1",
        )?
        .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?)
}

/// Deletes generated playlists whose kind starts with `prefix` and isn't in `keep`.
pub fn remove_system_except(conn: &Connection, prefix: &str, keep: &[String]) -> Result<()> {
    let kinds: Vec<String> = conn
        .prepare_cached("SELECT system_kind FROM playlists WHERE system_kind LIKE ?1 || '%'")?
        .query_map([prefix], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for k in kinds.iter().filter(|k| !keep.contains(k)) {
        conn.execute("DELETE FROM playlists WHERE system_kind = ?1", [k])?;
    }
    Ok(())
}

fn touch(tx: &Connection, id: &str) -> Result<()> {
    tx.prepare_cached("UPDATE playlists SET updated_at = ?2 WHERE id = ?1")?
        .execute((id, unix_now()))?;
    Ok(())
}

/// Creates an empty playlist at the end of the sidebar and returns its id.
pub fn create(conn: &Connection, name: &str, description: Option<&str>) -> Result<String> {
    let id = new_id();
    let now = unix_now();
    conn.prepare_cached(
        "INSERT INTO playlists (id, name, description, position, created_at, updated_at)
         VALUES (?1, ?2, ?3, (SELECT coalesce(max(position), 0) + 1 FROM playlists), ?4, ?4)",
    )?
    .execute((&id, name.trim(), description, now))?;
    Ok(id)
}

/// Changes name and/or description. An empty description clears it.
pub fn update(
    conn: &Connection,
    id: &str,
    name: Option<&str>,
    description: Option<&str>,
) -> Result<()> {
    editable(conn, id)?;
    if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) {
        conn.prepare_cached("UPDATE playlists SET name = ?2 WHERE id = ?1")?
            .execute((id, n))?;
    }
    if let Some(d) = description {
        let d = Some(d.trim()).filter(|d| !d.is_empty());
        conn.prepare_cached("UPDATE playlists SET description = ?2 WHERE id = ?1")?
            .execute((id, d))?;
    }
    touch(conn, id)
}

pub fn set_cover(conn: &Connection, id: &str, path: Option<&str>) -> Result<()> {
    editable(conn, id)?;
    conn.prepare_cached("UPDATE playlists SET cover_path = ?2 WHERE id = ?1")?
        .execute((id, path))?;
    touch(conn, id)
}

pub fn set_pinned(conn: &Connection, id: &str, pinned: bool) -> Result<()> {
    conn.prepare_cached("UPDATE playlists SET pinned = ?2 WHERE id = ?1")?
        .execute((id, pinned))?;
    Ok(())
}

pub fn set_keep_downloaded(conn: &Connection, id: &str, keep: bool) -> Result<()> {
    exists(conn, id)?;
    conn.prepare_cached("UPDATE playlists SET keep_downloaded = ?2 WHERE id = ?1")?
        .execute((id, keep))?;
    Ok(())
}

pub fn keeps_downloaded(conn: &Connection, id: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT keep_downloaded FROM playlists WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?
        .unwrap_or(false))
}

/// Every track of the playlist, in order.
pub fn all_tracks(conn: &Connection, id: &str) -> Result<Vec<Track>> {
    if let Some(rules) = smart_rules(conn, id)? {
        let mut out = Vec::new();
        loop {
            let page = crate::smart::tracks(conn, &rules, out.len() as u32, 1000)?;
            let done = page.len() < 1000;
            out.extend(page);
            if done {
                return Ok(out);
            }
        }
    }
    let sql = format!(
        "SELECT {TRACK_COLUMNS} FROM playlist_items i JOIN tracks t ON t.id = i.track_id
         WHERE i.playlist_id = ?1 ORDER BY i.position"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([id], track_from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn delete(conn: &Connection, id: &str) -> Result<()> {
    conn.prepare_cached("DELETE FROM playlists WHERE id = ?1")?
        .execute([id])?;
    Ok(())
}

/// Copies a playlist (items included) right after the original.
pub fn duplicate(conn: &mut Connection, id: &str, name: &str) -> Result<String> {
    let tx = conn.transaction()?;
    exists(&tx, id)?;
    let new = new_id();
    let now = unix_now();
    tx.execute(
        "INSERT INTO playlists (id, name, description, cover_path, smart_rules, position,
                                created_at, updated_at)
         SELECT ?2, ?3, description, cover_path, smart_rules,
                position + (coalesce((SELECT min(q.position) FROM playlists q
                                       WHERE q.position > p.position), position + 1)
                            - position) / 2,
                ?4, ?4
           FROM playlists p WHERE id = ?1",
        (id, &new, name, now),
    )?;
    tx.execute(
        "INSERT INTO playlist_items (playlist_id, track_id, position, added_at)
         SELECT ?2, track_id, position, ?3 FROM playlist_items WHERE playlist_id = ?1",
        (id, &new, now),
    )?;
    tx.commit()?;
    Ok(new)
}

/// Moves a playlist in the sidebar between `prev` and `next` (either may be `None`).
pub fn move_playlist(
    conn: &mut Connection,
    id: &str,
    prev: Option<&str>,
    next: Option<&str>,
) -> Result<()> {
    let tx = conn.transaction()?;
    let pos = |pid: Option<&str>| -> Result<Option<f64>> {
        let Some(pid) = pid else { return Ok(None) };
        Ok(tx
            .prepare_cached("SELECT position FROM playlists WHERE id = ?1")?
            .query_row([pid], |r| r.get(0))
            .optional()?)
    };
    let (mut lo, mut hi) = (pos(prev)?, pos(next)?);
    if gap_too_small(lo, hi) {
        renumber(
            &tx,
            "SELECT rowid FROM playlists ORDER BY position, rowid",
            (),
            "UPDATE playlists SET position = ?2 WHERE rowid = ?1",
        )?;
        (lo, hi) = (pos(prev)?, pos(next)?);
    }
    tx.prepare_cached("UPDATE playlists SET position = ?2 WHERE id = ?1")?
        .execute((id, between(lo, hi, 1, 0)))?;
    tx.commit()?;
    Ok(())
}

fn gap_too_small(lo: Option<f64>, hi: Option<f64>) -> bool {
    matches!((lo, hi), (Some(a), Some(b)) if (b - a) < MIN_GAP * 2.0)
}

/// Position `j` (0-based) of `n` evenly spaced values strictly between `lo` and `hi`.
fn between(lo: Option<f64>, hi: Option<f64>, n: usize, j: usize) -> f64 {
    let step = |a: f64, b: f64| (b - a) / (n as f64 + 1.0);
    match (lo, hi) {
        (Some(a), Some(b)) => a + step(a, b) * (j as f64 + 1.0),
        (Some(a), None) => a + j as f64 + 1.0,
        (None, Some(b)) => b - (n - j) as f64,
        (None, None) => j as f64 + 1.0,
    }
}

/// Rewrites positions as 1, 2, 3… in the current order (read first, then
/// update: an `UPDATE` with a correlated subquery would see its own writes).
fn renumber<P: rusqlite::Params>(
    tx: &Connection,
    select: &str,
    params: P,
    update: &str,
) -> Result<()> {
    let ids: Vec<i64> = tx
        .prepare(select)?
        .query_map(params, |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut stmt = tx.prepare_cached(update)?;
    for (i, id) in ids.iter().enumerate() {
        stmt.execute((id, i as f64 + 1.0))?;
    }
    Ok(())
}

fn renumber_items(tx: &Transaction<'_>, playlist: &str) -> Result<()> {
    renumber(
        tx,
        "SELECT id FROM playlist_items WHERE playlist_id = ?1 ORDER BY position, id",
        [playlist],
        "UPDATE playlist_items SET position = ?2 WHERE id = ?1",
    )
}

fn item_position(tx: &Transaction<'_>, playlist: &str, item: Option<i64>) -> Result<Option<f64>> {
    let Some(item) = item else { return Ok(None) };
    Ok(tx
        .prepare_cached("SELECT position FROM playlist_items WHERE playlist_id = ?1 AND id = ?2")?
        .query_row((playlist, item), |r| r.get(0))
        .optional()?)
}

/// Neighbour positions around display index `index` (insert before it).
fn neighbours_at(
    tx: &Transaction<'_>,
    playlist: &str,
    index: u32,
) -> Result<(Option<f64>, Option<f64>)> {
    let mut stmt = tx.prepare_cached(
        "SELECT position FROM playlist_items WHERE playlist_id = ?1
         ORDER BY position LIMIT 2 OFFSET ?2",
    )?;
    let offset = i64::from(index) - 1;
    if offset < 0 {
        let first: Option<f64> = stmt.query_row((playlist, 0), |r| r.get(0)).optional()?;
        return Ok((None, first));
    }
    let rows: Vec<f64> = stmt
        .query_map((playlist, offset), |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok((rows.first().copied(), rows.get(1).copied()))
}

/// Adds `tracks` at display `index` (or at the end) and returns how many were added.
pub fn add_items(
    conn: &mut Connection,
    playlist: &str,
    tracks: &[Track],
    index: Option<u32>,
) -> Result<u32> {
    if tracks.is_empty() {
        return Ok(0);
    }
    upsert_tracks(conn, tracks)?;
    let tx = conn.transaction()?;
    items_editable(&tx, playlist)?;
    let bounds = |tx: &Transaction<'_>| -> Result<(Option<f64>, Option<f64>)> {
        match index {
            Some(i) => neighbours_at(tx, playlist, i),
            None => Ok((
                tx.prepare_cached(
                    "SELECT max(position) FROM playlist_items WHERE playlist_id = ?1",
                )?
                .query_row([playlist], |r| r.get(0))?,
                None,
            )),
        }
    };
    let (mut lo, mut hi) = bounds(&tx)?;
    if let (Some(a), Some(b)) = (lo, hi)
        && (b - a) / (tracks.len() as f64 + 1.0) < MIN_GAP
    {
        renumber_items(&tx, playlist)?;
        (lo, hi) = bounds(&tx)?;
    }
    let now = unix_now();
    {
        let mut insert = tx.prepare_cached(
            "INSERT INTO playlist_items (playlist_id, track_id, position, added_at)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (j, t) in tracks.iter().enumerate() {
            insert.execute((playlist, &t.video_id, between(lo, hi, tracks.len(), j), now))?;
        }
    }
    touch(&tx, playlist)?;
    tx.commit()?;
    Ok(tracks.len() as u32)
}

pub fn remove_items(conn: &mut Connection, playlist: &str, item_ids: &[i64]) -> Result<()> {
    let tx = conn.transaction()?;
    items_editable(&tx, playlist)?;
    {
        let mut del =
            tx.prepare_cached("DELETE FROM playlist_items WHERE playlist_id = ?1 AND id = ?2")?;
        for id in item_ids {
            del.execute((playlist, id))?;
        }
    }
    touch(&tx, playlist)?;
    tx.commit()?;
    Ok(())
}

/// Moves `item` between the items `prev` and `next` (either may be `None`
/// for the start/end). One `UPDATE`, unless the playlist needs renumbering.
pub fn move_item(
    conn: &mut Connection,
    playlist: &str,
    item: i64,
    prev: Option<i64>,
    next: Option<i64>,
) -> Result<()> {
    let tx = conn.transaction()?;
    items_editable(&tx, playlist)?;
    let (mut lo, mut hi) = (
        item_position(&tx, playlist, prev)?,
        item_position(&tx, playlist, next)?,
    );
    if gap_too_small(lo, hi) {
        renumber_items(&tx, playlist)?;
        (lo, hi) = (
            item_position(&tx, playlist, prev)?,
            item_position(&tx, playlist, next)?,
        );
    }
    tx.prepare_cached(
        "UPDATE playlist_items SET position = ?3 WHERE playlist_id = ?1 AND id = ?2",
    )?
    .execute((playlist, item, between(lo, hi, 1, 0)))?;
    touch(&tx, playlist)?;
    tx.commit()?;
    Ok(())
}

pub fn items_range(
    conn: &Connection,
    playlist: &str,
    offset: u32,
    limit: u32,
) -> Result<Vec<PlaylistItem>> {
    // Smart playlists: computed rows (negative ids: not removable items).
    if let Some(rules) = smart_rules(conn, playlist)? {
        return Ok(crate::smart::tracks(conn, &rules, offset, limit)?
            .into_iter()
            .enumerate()
            .map(|(i, track)| PlaylistItem {
                item_id: -(i64::from(offset) + i as i64 + 1),
                track,
                added_at: 0,
            })
            .collect());
    }
    let sql = format!(
        "SELECT {TRACK_COLUMNS}, i.id, i.added_at FROM playlist_items i
         JOIN tracks t ON t.id = i.track_id
         WHERE i.playlist_id = ?1
         ORDER BY i.position
         LIMIT ?2 OFFSET ?3"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map((playlist, limit.min(1000), offset), |r| {
        Ok(PlaylistItem {
            track: track_from_row(r)?,
            item_id: r.get(11)?,
            added_at: r.get(12)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// A service a local playlist can be linked to after a sync. YouTube Music
/// and the YouTube Data API share playlist ids, so they share the column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteService {
    YouTube,
    Spotify,
}

impl RemoteService {
    fn column(self) -> &'static str {
        match self {
            Self::YouTube => "remote_ytm_id",
            Self::Spotify => "remote_spotify_id",
        }
    }
}

/// The local playlist linked to `remote_id` on `service`.
pub fn find_linked(
    conn: &Connection,
    service: RemoteService,
    remote_id: &str,
) -> Result<Option<String>> {
    let sql = format!("SELECT id FROM playlists WHERE {} = ?1", service.column());
    Ok(conn
        .prepare_cached(&sql)?
        .query_row([remote_id], |r| r.get(0))
        .optional()?)
}

/// The id of `playlist` on `service`, if it was synced there.
pub fn remote_id(
    conn: &Connection,
    playlist: &str,
    service: RemoteService,
) -> Result<Option<String>> {
    let sql = format!("SELECT {} FROM playlists WHERE id = ?1", service.column());
    Ok(conn
        .prepare_cached(&sql)?
        .query_row([playlist], |r| r.get::<_, Option<String>>(0))
        .optional()?
        .flatten())
}

pub fn set_remote_id(
    conn: &Connection,
    playlist: &str,
    service: RemoteService,
    remote_id: &str,
) -> Result<()> {
    let sql = format!(
        "UPDATE playlists SET {} = ?2 WHERE id = ?1",
        service.column()
    );
    conn.prepare_cached(&sql)?.execute((playlist, remote_id))?;
    Ok(())
}

/// Forgets the link of `playlist` to `service` (the remote one is gone).
pub fn clear_remote_id(conn: &Connection, playlist: &str, service: RemoteService) -> Result<()> {
    let sql = format!(
        "UPDATE playlists SET {} = NULL WHERE id = ?1",
        service.column()
    );
    conn.prepare_cached(&sql)?.execute([playlist])?;
    Ok(())
}

/// Replaces the items of `playlist` with `tracks`, in that order. Tracks
/// that were already there keep their "added" date.
pub fn set_items(conn: &mut Connection, playlist: &str, tracks: &[Track]) -> Result<()> {
    upsert_tracks(conn, tracks)?;
    let tx = conn.transaction()?;
    items_editable(&tx, playlist)?;
    let added: std::collections::HashMap<String, i64> = tx
        .prepare_cached("SELECT track_id, min(added_at) FROM playlist_items WHERE playlist_id = ?1 GROUP BY track_id")?
        .query_map([playlist], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    tx.prepare_cached("DELETE FROM playlist_items WHERE playlist_id = ?1")?
        .execute([playlist])?;
    let now = unix_now();
    {
        let mut insert = tx.prepare_cached(
            "INSERT INTO playlist_items (playlist_id, track_id, position, added_at)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (i, t) in tracks.iter().enumerate() {
            let at = added.get(&t.video_id).copied().unwrap_or(now);
            insert.execute((playlist, &t.video_id, (i as f64 + 1.0) * 1024.0, at))?;
        }
    }
    touch(&tx, playlist)?;
    tx.commit()?;
    Ok(())
}

/// Track ids already in a playlist.
pub fn track_ids(conn: &Connection, playlist: &str) -> Result<std::collections::HashSet<String>> {
    Ok(conn
        .prepare_cached("SELECT track_id FROM playlist_items WHERE playlist_id = ?1")?
        .query_map([playlist], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// The local copy of a remote playlist, if it was saved before.
pub fn find_by_remote(conn: &Connection, remote_ytm_id: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT id FROM playlists WHERE remote_ytm_id = ?1")?
        .query_row([remote_ytm_id], |r| r.get(0))
        .optional()?)
}

/// Saves a remote playlist as a local one linked by `remote_ytm_id`.
pub fn import_remote(
    conn: &mut Connection,
    remote_ytm_id: &str,
    name: &str,
    description: Option<&str>,
    tracks: &[Track],
) -> Result<String> {
    if let Some(id) = find_by_remote(conn, remote_ytm_id)? {
        return Ok(id);
    }
    let id = create(conn, name, description)?;
    conn.prepare_cached("UPDATE playlists SET remote_ytm_id = ?2 WHERE id = ?1")?
        .execute((&id, remote_ytm_id))?;
    add_items(conn, &id, tracks, None)?;
    Ok(id)
}

/// Imports a remote playlist, or updates the linked one by adding the tracks
/// it doesn't have yet (at the end; local order is kept, and a track removed
/// here comes back while it's still in the remote). Returns the local id and
/// the tracks that were added.
pub fn sync_remote(
    conn: &mut Connection,
    remote_ytm_id: &str,
    name: &str,
    description: Option<&str>,
    tracks: &[Track],
) -> Result<(String, Vec<Track>)> {
    let Some(id) = find_by_remote(conn, remote_ytm_id)? else {
        let id = import_remote(conn, remote_ytm_id, name, description, tracks)?;
        return Ok((id, tracks.to_vec()));
    };
    let have: std::collections::HashSet<String> = conn
        .prepare_cached("SELECT track_id FROM playlist_items WHERE playlist_id = ?1")?
        .query_map([&id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut seen = std::collections::HashSet::new();
    let new: Vec<Track> = tracks
        .iter()
        .filter(|t| !have.contains(&t.video_id) && seen.insert(t.video_id.clone()))
        .cloned()
        .collect();
    if !new.is_empty() {
        add_items(conn, &id, &new, None)?;
    }
    Ok((id, new))
}

/// A new playlist with the union of `ids` (in order: the first playlist,
/// then what the next ones add), without repeated tracks. Returns its id.
pub fn merge(conn: &mut Connection, ids: &[String], name: &str) -> Result<String> {
    let mut seen = std::collections::HashSet::new();
    let mut tracks = Vec::new();
    for id in ids {
        exists(conn, id)?;
        for t in all_tracks(conn, id)? {
            if seen.insert(t.video_id.clone()) {
                tracks.push(t);
            }
        }
    }
    let new = create(conn, name, None)?;
    add_items(conn, &new, &tracks, None)?;
    Ok(new)
}

#[cfg(test)]
mod tests {
    use sonora_common::{ArtistRef, TrackKind};

    use super::playlist_origins;

    #[test]
    fn playlists_know_where_they_live() {
        assert_eq!(playlist_origins(false, false, None), vec!["sonora"]);
        assert_eq!(playlist_origins(true, false, None), vec!["ytm"]);
        assert_eq!(
            playlist_origins(true, false, Some("spotify".into())),
            vec!["ytm", "spotify"]
        );
        assert_eq!(
            playlist_origins(false, true, Some(String::new())),
            vec!["spotify"]
        );
    }

    use super::*;
    use crate::Database;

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

    fn order(c: &Connection, pl: &str) -> Vec<String> {
        items_range(c, pl, 0, 100)
            .unwrap()
            .into_iter()
            .map(|i| i.track.video_id)
            .collect()
    }

    fn open() -> (tempfile::TempDir, Database) {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        (dir, db)
    }

    #[test]
    fn ids_look_like_uuids_and_differ() {
        let a = new_id();
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "4");
        assert_ne!(a, new_id());
    }

    #[test]
    fn duplicates_are_found_and_joined_without_losing_songs() {
        let (_d, db) = open();
        db.write_blocking(|c| {
            let full = create(c, "Phonk", None)?;
            add_items(c, &full, &[track("a"), track("b")], None)?;
            let partial = create(c, "phonk ", None)?;
            add_items(c, &partial, &[track("b"), track("c")], None)?;
            let empty = create(c, "PHONK", None)?;
            let other = create(c, "Rock", None)?;
            // Linked to two different Spotify playlists: not copies.
            let s1 = create(c, "Mix", None)?;
            let s2 = create(c, "Mix", None)?;
            c.execute(
                "UPDATE playlists SET remote_spotify_id = 's1' WHERE id = ?1",
                [&s1],
            )?;
            c.execute(
                "UPDATE playlists SET remote_spotify_id = 's2' WHERE id = ?1",
                [&s2],
            )?;
            c.execute(
                "UPDATE playlists SET cloud_id = 'cloud-p' WHERE id = ?1",
                [&partial],
            )?;
            let groups = duplicate_groups(c)?;
            assert_eq!(groups.len(), 1);
            let g = &groups[0];
            assert_eq!(g.keep_id, full);
            assert_eq!(g.copies.len(), 2);
            let copies: Vec<String> = g.copies.iter().map(|(id, _)| id.clone()).collect();
            let cloud = merge_duplicates(c, &full, &copies)?;
            assert_eq!(cloud, vec!["cloud-p".to_owned()]);
            assert_eq!(order(c, &full), ["a", "b", "c"]);
            assert!(get(c, &partial)?.is_none() && get(c, &empty)?.is_none());
            assert!(get(c, &other)?.is_some());
            assert!(duplicate_groups(c)?.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn the_picker_knows_which_playlists_already_have_the_songs() {
        let (_d, db) = open();
        db.write_blocking(|c| {
            let both = create(c, "Both", None)?;
            let one = create(c, "One", None)?;
            add_items(c, &both, &[track("a"), track("b")], None)?;
            add_items(c, &one, &[track("a")], None)?;
            let mut got = containing(c, &["a".into()])?;
            got.sort();
            let mut want = vec![both.clone(), one];
            want.sort();
            assert_eq!(got, want);
            assert_eq!(containing(c, &["a".into(), "b".into()])?, vec![both]);
            assert!(containing(c, &[])?.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn recently_played_follows_the_plays() {
        let (_d, db) = open();
        db.write_blocking(|c| {
            let old = create(c, "Old", None)?;
            let new = create(c, "New", None)?;
            let untouched = create(c, "Updated by the sync", None)?;
            add_items(c, &untouched, &[track("u")], None)?;
            for (pl, at) in [(&old, 10), (&new, 30), (&old, 20)] {
                let context = format!(r#"{{"kind":"playlist","id":"{pl}","name":"x"}}"#);
                crate::tracks::record_play(
                    c,
                    &crate::tracks::Play {
                        track: track("a"),
                        played_ms: 60_000,
                        skipped: false,
                        context: Some(context),
                        played_at: at,
                    },
                )?;
            }
            assert_eq!(recently_played(c, 10)?, vec![new.clone(), old.clone()]);
            assert_eq!(recently_played(c, 1)?, vec![new.clone()]);
            // An album and a DJ session count too; a plain search does not.
            for (ctx, at) in [
                (r#"{"kind":"album","id":"MPRE1","title":"Disco"}"#, 40),
                (r#"{"kind":"radio","seed":"DJ · Para ti"}"#, 50),
                (r#"{"kind":"search","query":"x"}"#, 60),
            ] {
                crate::tracks::record_play(
                    c,
                    &crate::tracks::Play {
                        track: track("b"),
                        played_ms: 60_000,
                        skipped: false,
                        context: Some(ctx.into()),
                        played_at: at,
                    },
                )?;
            }
            let recent = recent_contexts(c, 10)?;
            let kinds: Vec<&str> = recent.iter().map(|r| r.kind.as_str()).collect();
            assert_eq!(kinds, ["dj", "album", "playlist", "playlist"]);
            assert_eq!(recent[1].name, "Disco");
            assert_eq!(recent[2].id, new);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn add_insert_move_remove() {
        let (_d, db) = open();
        db.write_blocking(|c| {
            let pl = create(c, " Mix ", None)?;
            add_items(c, &pl, &[track("a"), track("b"), track("c")], None)?;
            add_items(c, &pl, &[track("x"), track("y")], Some(1))?;
            assert_eq!(order(c, &pl), ["a", "x", "y", "b", "c"]);
            add_items(c, &pl, &[track("z")], Some(0))?;
            assert_eq!(order(c, &pl), ["z", "a", "x", "y", "b", "c"]);

            let items = items_range(c, &pl, 0, 100)?;
            let id = |v: &str| {
                items
                    .iter()
                    .find(|i| i.track.video_id == v)
                    .unwrap()
                    .item_id
            };
            // Move "c" between "z" and "a", then "z" to the end.
            move_item(c, &pl, id("c"), Some(id("z")), Some(id("a")))?;
            move_item(c, &pl, id("z"), Some(id("b")), None)?;
            assert_eq!(order(c, &pl), ["c", "a", "x", "y", "b", "z"]);

            remove_items(c, &pl, &[id("x"), id("y")])?;
            assert_eq!(order(c, &pl), ["c", "a", "b", "z"]);
            let info = get(c, &pl)?.unwrap();
            assert_eq!(
                (info.name.as_str(), info.track_count, info.duration_ms),
                ("Mix", 4, 4000)
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn repeated_moves_renumber_when_gaps_vanish() {
        let (_d, db) = open();
        db.write_blocking(|c| {
            let pl = create(c, "P", None)?;
            add_items(c, &pl, &[track("a"), track("b"), track("c")], None)?;
            let items = items_range(c, &pl, 0, 10)?;
            let (a, b, cc) = (items[0].item_id, items[1].item_id, items[2].item_id);
            // Halving the gap 100 times would underflow without renumbering.
            for i in 0..100 {
                if i % 2 == 0 {
                    move_item(c, &pl, cc, Some(a), Some(b))?;
                } else {
                    move_item(c, &pl, b, Some(a), Some(cc))?;
                }
            }
            let got = order(c, &pl);
            assert_eq!(got.len(), 3);
            assert_eq!(got[0], "a");
            assert_eq!(got, ["a", "b", "c"]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn rename_describe_duplicate_delete_and_sidebar_order() {
        let (_d, db) = open();
        db.write_blocking(|c| {
            let one = create(c, "One", None)?;
            let two = create(c, "Two", None)?;
            add_items(c, &one, &[track("a")], None)?;
            update(c, &one, Some("Uno"), Some("desc"))?;
            let copy = duplicate(c, &one, "Uno (copia)")?;
            let names: Vec<String> = list(c)?.into_iter().map(|p| p.name).collect();
            assert_eq!(names, ["Uno", "Uno (copia)", "Two"]);
            assert_eq!(get(c, &copy)?.unwrap().track_count, 1);
            assert_eq!(get(c, &copy)?.unwrap().description.as_deref(), Some("desc"));
            update(c, &one, None, Some(""))?;
            assert_eq!(get(c, &one)?.unwrap().description, None);

            move_playlist(c, &two, None, Some(&one))?;
            let names: Vec<String> = list(c)?.into_iter().map(|p| p.name).collect();
            assert_eq!(names, ["Two", "Uno", "Uno (copia)"]);

            set_pinned(c, &copy, true)?;
            assert_eq!(list(c)?[0].id, copy);
            delete(c, &one)?;
            assert!(get(c, &one)?.is_none());
            assert_eq!(list(c)?.len(), 2);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn importing_a_remote_playlist_is_idempotent() {
        let (_d, db) = open();
        db.write_blocking(|c| {
            let id = import_remote(c, "PL1", "Remote", None, &[track("a"), track("b")])?;
            assert_eq!(import_remote(c, "PL1", "Remote", None, &[])?, id);
            assert_eq!(get(c, &id)?.unwrap().remote_ytm_id.as_deref(), Some("PL1"));
            assert_eq!(order(c, &id), ["a", "b"]);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn folders_hold_playlists_and_give_them_back_on_delete() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::Database::open(&dir.path().join("sonora.db")).unwrap();
        let (outer, inner, p) = db
            .write_blocking(|c| {
                let outer = create_folder(c, "  Moods ", None)?;
                let inner = create_folder(c, "Calm", Some(&outer))?;
                let p = create(c, "Rain", None)?;
                set_folder(c, &p, Some(&inner))?;
                rename_folder(c, &outer, "Feelings")?;
                Ok((outer, inner, p))
            })
            .unwrap();
        let fs = db.read(folders).unwrap();
        assert_eq!(
            fs.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["Feelings", "Calm"]
        );
        assert_eq!(fs[1].parent_id.as_deref(), Some(outer.as_str()));
        let pid = p.clone();
        let info = db.read(move |c| get(c, &pid)).unwrap().unwrap();
        assert_eq!(info.folder_id.as_deref(), Some(inner.as_str()));
        // Deleting the inner folder moves the playlist up to "Feelings".
        let inner2 = inner.clone();
        db.write_blocking(move |c| delete_folder(c, &inner2))
            .unwrap();
        let pid = p.clone();
        let info = db.read(move |c| get(c, &pid)).unwrap().unwrap();
        assert_eq!(info.folder_id.as_deref(), Some(outer.as_str()));
        assert!(db.write_blocking(|c| create_folder(c, " ", None)).is_err());
        assert!(
            db.write_blocking(move |c| set_folder(c, &p, Some("nope")))
                .is_err()
        );
    }

    #[test]
    fn remote_sync_adds_only_new_tracks() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        let (id, added) = db
            .write_blocking(|c| sync_remote(c, "PLx", "Mix", None, &[track("a"), track("b")]))
            .unwrap();
        assert_eq!(added.len(), 2);
        let id2 = id.clone();
        // The user removed "b" locally; the remote gained "c".
        db.write_blocking(move |c| {
            let items = items_range(c, &id2, 0, 10)?;
            remove_items(c, &id2, &[items[1].item_id])
        })
        .unwrap();
        let (again, added) = db
            .write_blocking(|c| {
                sync_remote(
                    c,
                    "PLx",
                    "Mix",
                    None,
                    &[track("a"), track("b"), track("c"), track("c")],
                )
            })
            .unwrap();
        assert_eq!((again.as_str(), added.len()), (id.as_str(), 2));
        let ids: Vec<String> = db
            .read(move |c| items_range(c, &id, 0, 10))
            .unwrap()
            .into_iter()
            .map(|i| i.track.video_id)
            .collect();
        assert_eq!(ids, ["a", "b", "c"]);
    }

    #[test]
    fn smart_playlists_compute_their_tracks() {
        use crate::smart::{Field, Op, Rule, RuleValue, SmartRules};
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        let rules = SmartRules {
            rules: vec![Rule {
                field: Field::Title,
                op: Op::StartsWith,
                value: RuleValue::Text("A".into()),
            }],
            ..SmartRules::default()
        };
        let r = rules.clone();
        let id = db
            .write_blocking(move |c| {
                upsert_tracks(c, &[track("a"), track("b"), track("ab")])?;
                create_smart(c, "Starts with A", &r)
            })
            .unwrap();
        let id2 = id.clone();
        let info = db.read(move |c| get(c, &id2)).unwrap().unwrap();
        assert_eq!(info.track_count, 2);
        assert_eq!(info.smart, Some(rules));
        let id2 = id.clone();
        let items = db.read(move |c| items_range(c, &id2, 0, 10)).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|i| i.item_id < 0));
        let id2 = id.clone();
        assert!(
            db.write_blocking(move |c| add_items(c, &id2, &[track("z")], None))
                .is_err()
        );
        assert_eq!(db.read(move |c| all_tracks(c, &id)).unwrap().len(), 2);
    }

    #[test]
    fn merge_keeps_order_without_repeats() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        let merged = db
            .write_blocking(|c| {
                let a = create(c, "A", None)?;
                let b = create(c, "B", None)?;
                add_items(c, &a, &[track("x"), track("y")], None)?;
                add_items(c, &b, &[track("y"), track("z"), track("x")], None)?;
                merge(c, &[a, b], "A + B")
            })
            .unwrap();
        let ids: Vec<String> = db
            .read(move |c| all_tracks(c, &merged))
            .unwrap()
            .into_iter()
            .map(|t| t.video_id)
            .collect();
        assert_eq!(ids, ["x", "y", "z"]);
    }

    #[test]
    fn playlists_link_to_remote_services() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            let id = create(c, "Para correr", None)?;
            assert_eq!(remote_id(c, &id, RemoteService::Spotify)?, None);
            set_remote_id(c, &id, RemoteService::Spotify, "sp1")?;
            set_remote_id(c, &id, RemoteService::YouTube, "PL1")?;
            assert_eq!(
                remote_id(c, &id, RemoteService::Spotify)?.as_deref(),
                Some("sp1")
            );
            assert_eq!(
                find_linked(c, RemoteService::YouTube, "PL1")?.as_deref(),
                Some(id.as_str())
            );
            assert_eq!(find_linked(c, RemoteService::Spotify, "PL1")?, None);
            assert!(track_ids(c, &id)?.is_empty());
            Ok(())
        })
        .unwrap();
    }
}
