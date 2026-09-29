//! Backup and restore (docs/specs/settings.md, "Avanzado"): one ZIP with a
//! consistent copy of the database (settings, library, playlists, history,
//! stats) and the custom playlist covers. Caches, downloaded music and
//! secrets (they live in the OS keychain) are never included.
//!
//! Restoring is staged: the checked database is written next to the live
//! one as `<db>.restore` and swapped in by [`apply_pending`] on the next
//! start, before anything opens it.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;

use crate::migrations::migrations;
use crate::{Error, Result};

const MANIFEST: &str = "manifest.json";
const DB_ENTRY: &str = "sonora.db";
const COVERS: &str = "covers/";
const APP: &str = "sonora";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Manifest {
    pub app: String,
    pub app_version: String,
    /// Unix seconds.
    pub created_at: i64,
    /// Database migration version.
    pub schema_version: u32,
    pub tracks: u32,
    pub playlists: u32,
}

fn other(msg: impl Into<String>) -> Error {
    Error::Other(msg.into())
}

fn io(e: std::io::Error) -> Error {
    Error::Common(e.into())
}

fn zip_err(e: zip::result::ZipError) -> Error {
    other(format!("zip: {e}"))
}

fn schema_version(conn: &Connection) -> Result<u32> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

fn count(conn: &Connection, table: &str) -> u32 {
    conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap_or(0)
}

/// Latest schema this build understands.
fn latest_schema() -> Result<u32> {
    let mut probe = Connection::open_in_memory()?;
    migrations().to_latest(&mut probe)?;
    schema_version(&probe)
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Writes a backup ZIP of the live database `conn` and `covers_dir` to `out`.
pub fn create(
    conn: &Connection,
    covers_dir: Option<&Path>,
    out: &Path,
    app_version: &str,
    now: i64,
) -> Result<Manifest> {
    // `VACUUM INTO` makes a consistent, compact copy even while the app runs.
    let tmp = out.with_extension("db.tmp");
    let _ = std::fs::remove_file(&tmp);
    conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy()])?;
    let result = (|| {
        {
            // URLs of streams expire within hours: don't carry them over.
            let copy = Connection::open(&tmp)?;
            copy.execute_batch("DELETE FROM stream_urls; DELETE FROM api_cache; VACUUM;")?;
        }
        let manifest = Manifest {
            app: APP.into(),
            app_version: app_version.into(),
            created_at: now,
            schema_version: schema_version(conn)?,
            tracks: count(conn, "tracks"),
            playlists: count(conn, "playlists"),
        };
        let mut zip = zip::ZipWriter::new(File::create(out).map_err(io)?);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file(MANIFEST, opts).map_err(zip_err)?;
        zip.write_all(&serde_json::to_vec_pretty(&manifest)?)
            .map_err(io)?;
        zip.start_file(DB_ENTRY, opts).map_err(zip_err)?;
        std::io::copy(&mut File::open(&tmp).map_err(io)?, &mut zip).map_err(io)?;
        if let Some(dir) = covers_dir.filter(|d| d.is_dir()) {
            for entry in std::fs::read_dir(dir).map_err(io)?.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !entry.path().is_file() || !safe_name(&name) {
                    continue;
                }
                zip.start_file(format!("{COVERS}{name}"), opts)
                    .map_err(zip_err)?;
                std::io::copy(&mut File::open(entry.path()).map_err(io)?, &mut zip).map_err(io)?;
            }
        }
        zip.finish().map_err(zip_err)?;
        Ok(manifest)
    })();
    let _ = std::fs::remove_file(&tmp);
    if result.is_err() {
        let _ = std::fs::remove_file(out);
    }
    result
}

/// Where a staged restore waits for the next start.
pub fn pending_path(db_path: &Path) -> PathBuf {
    db_path.with_extension("db.restore")
}

/// Checks a backup and stages it: the database goes to
/// [`pending_path`] and the covers into `covers_dir` (added, never deleted).
pub fn stage_restore(
    zip_path: &Path,
    db_path: &Path,
    covers_dir: Option<&Path>,
) -> Result<Manifest> {
    let mut zip = zip::ZipArchive::new(File::open(zip_path).map_err(io)?).map_err(zip_err)?;
    let manifest: Manifest = {
        let mut entry = zip
            .by_name(MANIFEST)
            .map_err(|_| other("not a Sonora backup (no manifest)"))?;
        let mut text = String::new();
        entry.read_to_string(&mut text).map_err(io)?;
        serde_json::from_str(&text)?
    };
    if manifest.app != APP {
        return Err(other("not a Sonora backup"));
    }
    if manifest.schema_version > latest_schema()? {
        return Err(other("backup made by a newer version of Sonora"));
    }
    let staged = pending_path(db_path);
    let tmp = staged.with_extension("restore.tmp");
    {
        let mut entry = zip
            .by_name(DB_ENTRY)
            .map_err(|_| other("backup has no database"))?;
        let mut out = File::create(&tmp).map_err(io)?;
        std::io::copy(&mut entry, &mut out).map_err(io)?;
    }
    // The copy must be a healthy SQLite database of a known schema.
    let check = (|| {
        let conn = Connection::open_with_flags(&tmp, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let ok: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if ok != "ok" {
            return Err(other("the backup's database is damaged"));
        }
        if schema_version(&conn)? > latest_schema()? {
            return Err(other("backup made by a newer version of Sonora"));
        }
        Ok(())
    })();
    if let Err(e) = check {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, &staged).map_err(io)?;
    if let Some(dir) = covers_dir {
        std::fs::create_dir_all(dir).map_err(io)?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(zip_err)?;
            let Some(name) = entry.name().strip_prefix(COVERS).map(str::to_owned) else {
                continue;
            };
            if !safe_name(&name) {
                continue;
            }
            let mut out = File::create(dir.join(&name)).map_err(io)?;
            std::io::copy(&mut entry, &mut out).map_err(io)?;
        }
    }
    Ok(manifest)
}

/// Swaps a staged restore in before the database is opened. The replaced
/// database is kept as `<db>.before-restore`. Returns whether it swapped.
pub fn apply_pending(db_path: &Path) -> Result<bool> {
    let staged = pending_path(db_path);
    if !staged.is_file() {
        return Ok(false);
    }
    if db_path.is_file() {
        let old = db_path.with_extension("db.before-restore");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(db_path, &old).map_err(io)?;
    }
    for ext in ["db-wal", "db-shm"] {
        let _ = std::fs::remove_file(db_path.with_extension(ext));
    }
    std::fs::rename(&staged, db_path).map_err(io)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    fn library(dir: &Path) -> PathBuf {
        let path = dir.join("sonora.db");
        let db = Database::open(&path).unwrap();
        db.write_blocking(|c| {
            c.execute_batch(
                "INSERT INTO tracks (id, title, artist_names, kind, added_at, updated_at)
                   VALUES ('a', 'Song', 'Artist', 'song', 1, 1);
                 INSERT INTO stream_urls (video_id, format, data, expires_at)
                   VALUES ('a', 'm4a', '{}', 9);",
            )?;
            Ok(())
        })
        .unwrap();
        path
    }

    #[test]
    fn backup_round_trip_restores_library_and_covers() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir_all(src.join("covers")).unwrap();
        let db_path = library(&src);
        std::fs::write(src.join("covers/pl-1.jpg"), b"jpeg").unwrap();
        std::fs::write(src.join("covers/.hidden"), b"x").unwrap();
        let zip = dir.path().join("backup.zip");
        let manifest = {
            let conn = Connection::open(&db_path).unwrap();
            create(&conn, Some(&src.join("covers")), &zip, "0.1.0", 42).unwrap()
        };
        assert_eq!(manifest.tracks, 1);
        assert_eq!(manifest.created_at, 42);

        let dst = dir.path().join("dst");
        std::fs::create_dir_all(&dst).unwrap();
        let live = dst.join("sonora.db");
        std::fs::write(&live, b"old").unwrap();
        let staged = stage_restore(&zip, &live, Some(&dst.join("covers"))).unwrap();
        assert_eq!(staged, manifest);
        assert!(dst.join("covers/pl-1.jpg").is_file());
        assert!(!dst.join("covers/.hidden").exists());
        assert!(apply_pending(&live).unwrap());
        assert!(!apply_pending(&live).unwrap(), "only once");
        assert_eq!(
            std::fs::read(dst.join("sonora.db.before-restore")).unwrap(),
            b"old"
        );

        let conn = Connection::open(&live).unwrap();
        let title: String = conn
            .query_row("SELECT title FROM tracks WHERE id = 'a'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(title, "Song");
        let urls: u32 = conn
            .query_row("SELECT count(*) FROM stream_urls", [], |r| r.get(0))
            .unwrap();
        assert_eq!(urls, 0, "expiring stream URLs are not backed up");
    }

    #[test]
    fn foreign_or_damaged_zips_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let live = dir.path().join("sonora.db");
        let zip_path = dir.path().join("x.zip");
        {
            let mut zip = zip::ZipWriter::new(File::create(&zip_path).unwrap());
            zip.start_file("hello.txt", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"hi").unwrap();
            zip.finish().unwrap();
        }
        assert!(stage_restore(&zip_path, &live, None).is_err());

        let bad = dir.path().join("bad.zip");
        {
            let mut zip = zip::ZipWriter::new(File::create(&bad).unwrap());
            let m = Manifest {
                app: APP.into(),
                app_version: "9".into(),
                created_at: 0,
                schema_version: 1,
                tracks: 0,
                playlists: 0,
            };
            zip.start_file(MANIFEST, SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&serde_json::to_vec(&m).unwrap()).unwrap();
            zip.start_file(DB_ENTRY, SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"not a database").unwrap();
            zip.finish().unwrap();
        }
        assert!(stage_restore(&bad, &live, None).is_err());
        assert!(!pending_path(&live).exists());
    }
}
