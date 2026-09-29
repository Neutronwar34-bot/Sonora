//! Connection management: one writer thread with a job queue and a small pool
//! of read connections. SQLite runs in WAL mode so reads never wait for writes.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, mpsc};

use rusqlite::{Connection, OpenFlags};
use tokio::sync::oneshot;

use crate::migrations::migrations;
use crate::{Error, Result};

const READERS: usize = 3;

type Job = Box<dyn FnOnce(&mut Connection) + Send>;

pub struct Database {
    path: PathBuf,
    writer: mpsc::Sender<Job>,
    readers: Vec<Mutex<Connection>>,
    next_reader: AtomicUsize,
}

/// Opens a connection with the PRAGMAs from the spec.
fn open_connection(path: &Path, flags: OpenFlags) -> Result<Connection> {
    let conn = Connection::open_with_flags(path, flags)?;
    conn.execute_batch(
        "PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA mmap_size = 268435456;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -16000;
         PRAGMA busy_timeout = 5000;",
    )?;
    conn.set_prepared_statement_cache_capacity(64);
    Ok(conn)
}

impl Database {
    /// Opens (creating if needed) the database, runs pending migrations and
    /// starts the writer thread. Call it off the main thread: it does disk I/O.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(sonora_common::Error::from)?;
        }
        let mut writer = open_connection(path, OpenFlags::default())?;
        let mode: String = writer.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        if !mode.eq_ignore_ascii_case("wal") {
            tracing::warn!(mode, "SQLite did not switch to WAL mode");
        }
        migrations().to_latest(&mut writer)?;

        let readers = (0..READERS)
            .map(|_| {
                let conn = open_connection(path, OpenFlags::default())?;
                conn.execute_batch("PRAGMA query_only = ON;")?;
                Ok(Mutex::new(conn))
            })
            .collect::<Result<Vec<_>>>()?;

        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("sonora-db-writer".into())
            .spawn(move || {
                let mut conn = writer;
                for job in rx {
                    job(&mut conn);
                }
            })
            .map_err(sonora_common::Error::from)?;

        Ok(Self {
            path: path.to_owned(),
            writer: tx,
            readers,
            next_reader: AtomicUsize::new(0),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn enqueue<F, R>(&self, f: F) -> Result<oneshot::Receiver<Result<R>>>
    where
        F: FnOnce(&mut Connection) -> Result<R> + Send + 'static,
        R: Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        self.writer
            .send(Box::new(move |conn| {
                let _ = tx.send(f(conn));
            }))
            .map_err(|_| Error::Closed)?;
        Ok(rx)
    }

    /// Runs `f` on the writer thread and awaits its result.
    pub async fn write<F, R>(&self, f: F) -> Result<R>
    where
        F: FnOnce(&mut Connection) -> Result<R> + Send + 'static,
        R: Send + 'static,
    {
        self.enqueue(f)?.await.map_err(|_| Error::Closed)?
    }

    /// Blocking variant of [`Database::write`] for non-async callers.
    pub fn write_blocking<F, R>(&self, f: F) -> Result<R>
    where
        F: FnOnce(&mut Connection) -> Result<R> + Send + 'static,
        R: Send + 'static,
    {
        self.enqueue(f)?
            .blocking_recv()
            .map_err(|_| Error::Closed)?
    }

    /// Queues `f` on the writer thread without waiting (fire-and-forget).
    /// Errors are logged.
    pub fn write_detached<F>(&self, f: F)
    where
        F: FnOnce(&mut Connection) -> Result<()> + Send + 'static,
    {
        let sent = self.writer.send(Box::new(move |conn| {
            if let Err(e) = f(conn) {
                tracing::warn!("detached write failed: {e}");
            }
        }));
        if sent.is_err() {
            tracing::warn!("detached write dropped: database closed");
        }
    }

    /// Runs `f` on a read connection. Blocking: from async code, call it inside
    /// `spawn_blocking` unless the query is known to be trivial.
    pub fn read<F, R>(&self, f: F) -> Result<R>
    where
        F: FnOnce(&Connection) -> Result<R>,
    {
        let start = self.next_reader.fetch_add(1, Ordering::Relaxed) % self.readers.len();
        for i in 0..self.readers.len() {
            if let Ok(conn) = self.readers[(start + i) % self.readers.len()].try_lock() {
                return f(&conn);
            }
        }
        let conn = self.readers[start]
            .lock()
            .map_err(|_| Error::Other("read connection poisoned".into()))?;
        f(&conn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_temp() -> (tempfile::TempDir, Database) {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        (dir, db)
    }

    fn insert_track(conn: &Connection, id: &str, title: &str, artists: &str) -> Result<()> {
        conn.execute(
            "INSERT INTO tracks (id, title, artist_names, kind, added_at, updated_at)
             VALUES (?1, ?2, ?3, 'song', 0, 0)",
            (id, title, artists),
        )?;
        Ok(())
    }

    #[test]
    fn migrates_a_database_with_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sonora.db");
        {
            // A database left by the first release (schema 001 only).
            let mut c = rusqlite::Connection::open(&path).unwrap();
            rusqlite_migration::Migrations::new(vec![rusqlite_migration::M::up(include_str!(
                "../migrations/001_initial.sql"
            ))])
            .to_latest(&mut c)
            .unwrap();
            c.execute(
                "INSERT INTO tracks (id, title, artist_names, kind, added_at, updated_at)
                 VALUES ('v1', 'Luna', 'A', 'song', 1, 1)",
                [],
            )
            .unwrap();
        }
        let db = Database::open(&path).unwrap();
        let (version, title): (i64, String) = db
            .read(|c| {
                Ok((
                    c.query_row("PRAGMA user_version", [], |r| r.get(0))?,
                    c.query_row("SELECT title FROM tracks WHERE id = 'v1'", [], |r| r.get(0))?,
                ))
            })
            .unwrap();
        assert_eq!((version, title.as_str()), (10, "Luna"));
        // FTS still finds the old row after migrating.
        assert_eq!(
            db.read(|c| crate::search::search_local(c, "lun", 5))
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn migrates_empty_database_to_latest() {
        let (_dir, db) = open_temp();
        let version: i64 = db
            .read(|c| Ok(c.query_row("PRAGMA user_version", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(version, 10);
        let tables: i64 = db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type = 'table'
                     AND name IN ('tracks','playlists','playlist_items','settings','downloads')",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(tables, 5);
    }

    #[test]
    fn reopening_keeps_data_and_does_not_remigrate() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sonora.db");
        {
            let db = Database::open(&path).unwrap();
            db.write_blocking(|c| insert_track(c, "a", "Uno", "X"))
                .unwrap();
        }
        let db = Database::open(&path).unwrap();
        let n: i64 = db
            .read(|c| Ok(c.query_row("SELECT count(*) FROM tracks", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn uses_wal_journal() {
        let (_dir, db) = open_temp();
        let mode: String = db
            .read(|c| Ok(c.query_row("PRAGMA journal_mode", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(mode.to_lowercase(), "wal");
    }

    #[test]
    fn fts5_is_available() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE VIRTUAL TABLE t USING fts5(x);")
            .unwrap();
    }

    #[test]
    fn fts_index_follows_tracks_and_ignores_diacritics() {
        let (_dir, db) = open_temp();
        db.write_blocking(|c| {
            insert_track(c, "a", "Canción del mariachi", "Los Lobos")?;
            insert_track(c, "b", "Otra cosa", "Nadie")?;
            c.execute("UPDATE tracks SET title = 'Desperado' WHERE id = 'b'", [])?;
            Ok(())
        })
        .unwrap();
        let search = |q: &'static str| {
            db.read(move |c| {
                let mut stmt = c.prepare_cached(
                    "SELECT t.id FROM tracks_fts JOIN tracks t ON t.rowid = tracks_fts.rowid
                     WHERE tracks_fts MATCH ?1 ORDER BY t.id",
                )?;
                let ids = stmt.query_map([q], |r| r.get::<_, String>(0))?;
                Ok(ids.collect::<rusqlite::Result<Vec<_>>>()?)
            })
            .unwrap()
        };
        assert_eq!(search("cancion"), vec!["a"]);
        assert_eq!(search("lob*"), vec!["a"]);
        assert_eq!(search("desperado"), vec!["b"]);
        assert!(search("otra").is_empty());
    }

    #[test]
    fn readers_cannot_write() {
        let (_dir, db) = open_temp();
        let res = db.read(|c| Ok(c.execute("DELETE FROM tracks", [])?));
        assert!(res.is_err());
    }

    #[tokio::test]
    async fn async_writes_are_serialized() {
        let (_dir, db) = open_temp();
        for i in 0..20 {
            let id = format!("t{i}");
            db.write(move |c| insert_track(c, &id, "x", "y"))
                .await
                .unwrap();
        }
        let n: i64 = db
            .read(|c| Ok(c.query_row("SELECT count(*) FROM tracks", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(n, 20);
    }
}
