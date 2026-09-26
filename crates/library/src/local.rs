//! Local files (docs/specs/library.md, "Archivos locales"): tracks
//! `local:<hash of the path>` with their albums and artists. An artist whose
//! name matches a YouTube Music artist already in the library (ignoring case)
//! reuses its id, so both show up together.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension};
use sonora_common::{AlbumRef, ArtistRef, Thumb, Track, TrackKind};

use crate::Result;
use crate::tracks::upsert_tracks;

/// Thumbnail URLs of local covers: `sonora-cover:<file name>` (the UI maps it
/// to the cover protocol).
pub const COVER_SCHEME: &str = "sonora-cover:";

/// What the scanner read from one file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LocalFile {
    pub path: String,
    /// Modification time (Unix seconds).
    pub mtime: i64,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub year: Option<u16>,
    pub duration_ms: Option<u64>,
    /// Cover file name in the covers directory.
    pub cover: Option<String>,
}

/// FNV-1a 64: stable across runs and Rust versions (unlike `DefaultHasher`).
pub fn stable_hash(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

pub fn track_id(path: &str) -> String {
    format!("local:{}", stable_hash(path))
}

/// Album key shared by the tracks of one album (and its cover file name).
pub fn album_key(album: &str, album_artist: Option<&str>) -> String {
    stable_hash(&format!(
        "{}\u{1f}{}",
        album_artist.unwrap_or("").to_lowercase(),
        album.to_lowercase()
    ))
}

/// Local files already in the library: path → modification time.
pub fn known_files(conn: &Connection) -> Result<HashMap<String, i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT local_path, coalesce(local_mtime, 0) FROM tracks WHERE local_path IS NOT NULL",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<HashMap<_, _>>>()?)
}

/// Files Sonora downloaded itself (skipped by the scanner: they are already tracks).
pub fn download_paths(conn: &Connection) -> Result<HashSet<String>> {
    let mut stmt =
        conn.prepare_cached("SELECT download_path FROM tracks WHERE download_path IS NOT NULL")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<HashSet<_>>>()?)
}

fn artist_id(conn: &Connection, name: &str) -> Result<String> {
    let found: Option<String> = conn
        .prepare_cached(
            "SELECT id FROM artists WHERE name = ?1 COLLATE NOCASE AND id NOT LIKE 'local:%'
              ORDER BY followed_at IS NULL, id LIMIT 1",
        )?
        .query_row([name.trim()], |r| r.get(0))
        .optional()?;
    Ok(found.unwrap_or_else(|| format!("local:{}", stable_hash(&name.trim().to_lowercase()))))
}

/// Adds or updates local files as tracks.
pub fn upsert_local(conn: &mut Connection, files: &[LocalFile]) -> Result<()> {
    let mut ids: HashMap<String, String> = HashMap::new();
    let mut tracks = Vec::with_capacity(files.len());
    for f in files {
        let mut artists = Vec::new();
        for name in &f.artists {
            let id = match ids.get(name) {
                Some(id) => id.clone(),
                None => {
                    let id = artist_id(conn, name)?;
                    ids.insert(name.clone(), id.clone());
                    id
                }
            };
            artists.push(ArtistRef {
                id: Some(id),
                name: name.clone(),
            });
        }
        tracks.push(Track {
            video_id: track_id(&f.path),
            title: f.title.clone(),
            artists,
            album: f.album.as_ref().map(|a| AlbumRef {
                id: Some(format!(
                    "local:{}",
                    album_key(
                        a,
                        f.album_artist
                            .as_deref()
                            .or(f.artists.first().map(String::as_str))
                    )
                )),
                title: a.clone(),
            }),
            duration_ms: f.duration_ms,
            thumbnail: f.cover.as_ref().map(|c| Thumb {
                url: format!("{COVER_SCHEME}{c}"),
                width: None,
                height: None,
            }),
            explicit: false,
            kind: TrackKind::Local,
            year: f.year,
        });
    }
    upsert_tracks(conn, &tracks)?;
    let tx = conn.transaction()?;
    {
        let mut stmt =
            tx.prepare_cached("UPDATE tracks SET local_path = ?2, local_mtime = ?3 WHERE id = ?1")?;
        for (t, f) in tracks.iter().zip(files) {
            stmt.execute((&t.video_id, &f.path, f.mtime))?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Forgets local files not in `present`. Tracks still in a playlist or liked
/// keep their row (without a file); the rest are deleted. Returns how many
/// files were forgotten.
pub fn remove_missing(conn: &mut Connection, present: &HashSet<String>) -> Result<usize> {
    let gone: Vec<(String, String)> = known_files(conn)?
        .into_keys()
        .filter(|p| !present.contains(p))
        .map(|p| (track_id(&p), p))
        .collect();
    let tx = conn.transaction()?;
    for (id, path) in &gone {
        let kept: bool = tx
            .prepare_cached(
                "SELECT liked_at IS NOT NULL
                     OR EXISTS (SELECT 1 FROM playlist_items WHERE track_id = ?1)
                     OR EXISTS (SELECT 1 FROM plays WHERE track_id = ?1)
                   FROM tracks WHERE id = ?1",
            )?
            .query_row([id], |r| r.get(0))
            .optional()?
            .unwrap_or(false);
        if kept {
            tx.execute(
                "UPDATE tracks SET local_path = NULL, local_mtime = NULL WHERE local_path = ?1",
                [path],
            )?;
        } else {
            tx.execute("DELETE FROM tracks WHERE local_path = ?1", [path])?;
        }
    }
    tx.commit()?;
    Ok(gone.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    fn file(path: &str, title: &str, artist: &str, album: &str) -> LocalFile {
        LocalFile {
            path: path.into(),
            mtime: 10,
            title: title.into(),
            artists: vec![artist.into()],
            album: Some(album.into()),
            cover: Some("local-abc.jpg".into()),
            ..LocalFile::default()
        }
    }

    #[test]
    fn hashes_are_stable() {
        assert_eq!(stable_hash(""), "cbf29ce484222325");
        assert_eq!(stable_hash("a"), "af63dc4c8601ec8c");
        assert_eq!(track_id("C:/m/a.mp3"), track_id("C:/m/a.mp3"));
        assert_ne!(track_id("C:/m/a.mp3"), track_id("C:/m/b.mp3"));
    }

    #[test]
    fn import_links_known_artists_and_forgets_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            // A YouTube Music artist already in the library.
            c.execute(
                "INSERT INTO artists (id, name, updated_at) VALUES ('UCdaft', 'Daft Punk', 0)",
                [],
            )?;
            upsert_local(
                c,
                &[
                    file("/m/1.flac", "One", "daft punk", "RAM"),
                    file("/m/2.flac", "Two", "Unknown Band", "Demo"),
                    file("/m/3.flac", "Three", "Unknown Band", "Demo"),
                ],
            )?;
            // Track 3 is in a playlist: it survives its file being deleted.
            let p = crate::playlists::create(c, "P", None)?;
            c.execute(
                "INSERT INTO playlist_items (playlist_id, track_id, position, added_at)
                 VALUES (?1, ?2, 1, 0)",
                (&p, track_id("/m/3.flac")),
            )?;
            Ok(())
        })
        .unwrap();
        let id1 = track_id("/m/1.flac");
        let (artist, thumb, kind, album): (String, String, String, String) = db
            .read(move |c| {
                Ok(c.query_row(
                    "SELECT (SELECT artist_id FROM track_artists WHERE track_id = t.id),
                            t.thumb_url, t.kind, t.album_id FROM tracks t WHERE t.id = ?1",
                    [&id1],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )?)
            })
            .unwrap();
        assert_eq!(artist, "UCdaft");
        assert_eq!(thumb, "sonora-cover:local-abc.jpg");
        assert_eq!(kind, "local");
        assert!(album.starts_with("local:"));
        assert_eq!(db.read(known_files).unwrap().len(), 3);

        let present = HashSet::from(["/m/1.flac".to_owned()]);
        let removed = db
            .write_blocking(move |c| remove_missing(c, &present))
            .unwrap();
        assert_eq!(removed, 2);
        let known = db.read(known_files).unwrap();
        assert_eq!(known.keys().collect::<Vec<_>>(), ["/m/1.flac"]);
        let rows: i64 = db
            .read(|c| Ok(c.query_row("SELECT count(*) FROM tracks", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(rows, 2, "track 3 kept for its playlist, track 2 deleted");
    }
}
