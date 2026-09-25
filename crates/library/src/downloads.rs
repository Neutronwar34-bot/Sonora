//! Persistent download queue (`downloads` table). The app claims queued jobs,
//! reports progress and completes them; on start, jobs left `running` by a
//! crash or exit go back to `queued`.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sonora_common::Track;
use sonora_common::cache::unix_now;
use specta::Type;

use crate::Result;
use crate::search::{TRACK_COLUMNS, track_from_row};
use crate::tracks::upsert_tracks;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DownloadStatus {
    Queued,
    Running,
    Paused,
    Failed,
    Done,
}

impl DownloadStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Failed => "failed",
            Self::Done => "done",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "running" => Self::Running,
            "paused" => Self::Paused,
            "failed" => Self::Failed,
            "done" => Self::Done,
            _ => Self::Queued,
        }
    }
}

/// A track to download, with what the album page tells about it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct NewDownload {
    pub track: Track,
    pub track_no: Option<u32>,
    pub album_artist: Option<String>,
    /// `album:<id>` or `playlist:<id>` when queued as part of a collection.
    pub collection: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct DownloadJob {
    pub id: i64,
    pub track: Track,
    pub status: DownloadStatus,
    pub format: String,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub error: Option<String>,
    pub track_no: Option<u32>,
    pub album_artist: Option<String>,
    pub collection: Option<String>,
    /// Final file, once done.
    pub path: Option<String>,
    pub updated_at: i64,
}

const JOB_SQL: &str = "d.id, d.status, d.format, d.bytes_done, d.bytes_total, d.error,
    d.track_no, d.album_artist, d.collection, t.download_path, d.updated_at";

fn job_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DownloadJob> {
    // TRACK_COLUMNS take indices 0..=10; the job columns follow.
    Ok(DownloadJob {
        track: track_from_row(r)?,
        id: r.get(11)?,
        status: DownloadStatus::parse(&r.get::<_, String>(12)?),
        format: r.get(13)?,
        bytes_done: r.get::<_, i64>(14)? as u64,
        bytes_total: r.get::<_, Option<i64>>(15)?.map(|b| b as u64),
        error: r.get(16)?,
        track_no: r.get(17)?,
        album_artist: r.get(18)?,
        collection: r.get(19)?,
        path: r.get(20)?,
        updated_at: r.get(21)?,
    })
}

fn select(where_order: &str) -> String {
    format!(
        "SELECT {TRACK_COLUMNS}, {JOB_SQL} FROM downloads d
         JOIN tracks t ON t.id = d.track_id {where_order}"
    )
}

/// Queues tracks that aren't downloaded or queued yet; returns how many were added.
pub fn enqueue(conn: &mut Connection, items: &[NewDownload], format: &str) -> Result<u32> {
    let tracks: Vec<Track> = items.iter().map(|i| i.track.clone()).collect();
    upsert_tracks(conn, &tracks)?;
    let now = unix_now();
    let tx = conn.transaction()?;
    let mut added = 0;
    {
        let mut skip = tx.prepare_cached(
            "SELECT 1 FROM tracks WHERE id = ?1 AND download_path IS NOT NULL
             UNION ALL
             SELECT 1 FROM downloads WHERE track_id = ?1 AND status IN ('queued','running','paused')
             LIMIT 1",
        )?;
        let mut insert = tx.prepare_cached(
            "INSERT INTO downloads (track_id, status, format, track_no, album_artist, collection,
                                    created_at, updated_at)
             VALUES (?1, 'queued', ?2, ?3, ?4, ?5, ?6, ?6)",
        )?;
        for item in items {
            let id = &item.track.video_id;
            if skip.query_row([id], |_| Ok(())).optional()?.is_some() {
                continue;
            }
            insert.execute((
                id,
                format,
                item.track_no,
                &item.album_artist,
                &item.collection,
                now,
            ))?;
            added += 1;
        }
    }
    tx.commit()?;
    Ok(added)
}

/// Marks up to `n` queued jobs as running (oldest first) and returns them.
pub fn claim(conn: &mut Connection, n: u32) -> Result<Vec<DownloadJob>> {
    let tx = conn.transaction()?;
    let ids: Vec<i64> = tx
        .prepare_cached("SELECT id FROM downloads WHERE status = 'queued' ORDER BY id LIMIT ?1")?
        .query_map([n], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let now = unix_now();
    let mut jobs = Vec::with_capacity(ids.len());
    for id in ids {
        tx.prepare_cached(
            "UPDATE downloads SET status = 'running', error = NULL, updated_at = ?2 WHERE id = ?1",
        )?
        .execute((id, now))?;
        jobs.push(
            tx.prepare_cached(&select("WHERE d.id = ?1"))?
                .query_row([id], job_from_row)?,
        );
    }
    tx.commit()?;
    Ok(jobs)
}

pub fn set_progress(conn: &Connection, id: i64, done: u64, total: Option<u64>) -> Result<()> {
    conn.prepare_cached(
        "UPDATE downloads SET bytes_done = ?2, bytes_total = ?3,
           progress = CASE WHEN ?3 > 0 THEN CAST(?2 AS REAL) / ?3 ELSE 0 END,
           updated_at = ?4
         WHERE id = ?1",
    )?
    .execute((id, done as i64, total.map(|t| t as i64), unix_now()))?;
    Ok(())
}

/// Finishes a job and records the file on the track.
pub fn complete(conn: &mut Connection, id: i64, track_id: &str, path: &str) -> Result<()> {
    let tx = conn.transaction()?;
    let now = unix_now();
    tx.prepare_cached(
        "UPDATE downloads SET status = 'done', progress = 1, error = NULL, updated_at = ?2
         WHERE id = ?1",
    )?
    .execute((id, now))?;
    tx.prepare_cached("UPDATE tracks SET download_path = ?2, updated_at = ?3 WHERE id = ?1")?
        .execute((track_id, path, now))?;
    tx.commit()?;
    Ok(())
}

pub fn fail(conn: &Connection, id: i64, error: &str) -> Result<()> {
    set_status(conn, &[id], DownloadStatus::Failed, Some(error))
}

/// A job interrupted without error (pause, shutdown) goes back to the queue.
pub fn requeue(conn: &Connection, id: i64) -> Result<()> {
    conn.prepare_cached(
        "UPDATE downloads SET status = 'queued', updated_at = ?2 WHERE id = ?1 AND status = 'running'",
    )?
    .execute((id, unix_now()))?;
    Ok(())
}

fn set_status(
    conn: &Connection,
    ids: &[i64],
    status: DownloadStatus,
    error: Option<&str>,
) -> Result<()> {
    let mut stmt = conn.prepare_cached(
        "UPDATE downloads SET status = ?2, error = ?3, updated_at = ?4 WHERE id = ?1",
    )?;
    let now = unix_now();
    for id in ids {
        stmt.execute((id, status.as_str(), error, now))?;
    }
    Ok(())
}

/// Pauses queued or running jobs (`None` = all of them).
pub fn pause(conn: &Connection, ids: Option<&[i64]>) -> Result<Vec<i64>> {
    let targets = match ids {
        Some(ids) => ids.to_vec(),
        None => ids_with(conn, "status IN ('queued','running')")?,
    };
    let mut stmt = conn.prepare_cached(
        "UPDATE downloads SET status = 'paused', updated_at = ?2
         WHERE id = ?1 AND status IN ('queued','running')",
    )?;
    for id in &targets {
        stmt.execute((id, unix_now()))?;
    }
    Ok(targets)
}

/// Resumes paused jobs and retries failed ones (`None` = all of them).
pub fn resume(conn: &Connection, ids: Option<&[i64]>) -> Result<()> {
    let targets = match ids {
        Some(ids) => ids.to_vec(),
        None => ids_with(conn, "status IN ('paused','failed')")?,
    };
    let mut stmt = conn.prepare_cached(
        "UPDATE downloads SET status = 'queued', error = NULL, updated_at = ?2
         WHERE id = ?1 AND status IN ('paused','failed')",
    )?;
    for id in &targets {
        stmt.execute((id, unix_now()))?;
    }
    Ok(())
}

/// Removes unfinished jobs (the caller stops them and deletes `.part` files).
pub fn cancel(conn: &Connection, ids: &[i64]) -> Result<()> {
    let mut stmt =
        conn.prepare_cached("DELETE FROM downloads WHERE id = ?1 AND status != 'done'")?;
    for id in ids {
        stmt.execute([id])?;
    }
    Ok(())
}

/// Forgets finished and failed jobs (files stay).
pub fn clear_finished(conn: &Connection) -> Result<()> {
    conn.execute(
        "DELETE FROM downloads WHERE status IN ('done','failed')",
        [],
    )?;
    Ok(())
}

/// Jobs left `running` by a previous session go back to the queue.
pub fn reset_running(conn: &Connection) -> Result<u32> {
    Ok(conn.execute(
        "UPDATE downloads SET status = 'queued' WHERE status = 'running'",
        [],
    )? as u32)
}

fn ids_with(conn: &Connection, cond: &str) -> Result<Vec<i64>> {
    let sql = format!("SELECT id FROM downloads WHERE {cond}");
    Ok(conn
        .prepare(&sql)?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn get(conn: &Connection, id: i64) -> Result<Option<DownloadJob>> {
    Ok(conn
        .prepare_cached(&select("WHERE d.id = ?1"))?
        .query_row([id], job_from_row)
        .optional()?)
}

/// Active jobs first (in queue order), then the most recent finished ones.
pub fn list(conn: &Connection, limit: u32) -> Result<Vec<DownloadJob>> {
    let sql = select(
        "ORDER BY CASE d.status WHEN 'running' THEN 0 WHEN 'queued' THEN 1 WHEN 'paused' THEN 2
                  WHEN 'failed' THEN 3 ELSE 4 END,
                  CASE WHEN d.status = 'done' THEN -d.updated_at ELSE d.id END
         LIMIT ?1",
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([limit.min(5000)], job_from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Forgets a downloaded file (the caller deletes it) and returns its path.
pub fn remove_download(conn: &mut Connection, track_id: &str) -> Result<Option<String>> {
    let tx = conn.transaction()?;
    let path: Option<String> = tx
        .prepare_cached("SELECT download_path FROM tracks WHERE id = ?1")?
        .query_row([track_id], |r| r.get(0))
        .optional()?
        .flatten();
    tx.prepare_cached("UPDATE tracks SET download_path = NULL WHERE id = ?1")?
        .execute([track_id])?;
    tx.prepare_cached("DELETE FROM downloads WHERE track_id = ?1")?
        .execute([track_id])?;
    tx.commit()?;
    Ok(path)
}

/// Ids (among `ids`) that are downloaded, for "downloaded" badges.
pub fn downloaded_ids(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached("SELECT id FROM tracks WHERE download_path IS NOT NULL")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[cfg(test)]
mod tests {
    use sonora_common::{ArtistRef, TrackKind};

    use super::*;
    use crate::Database;

    fn item(id: &str) -> NewDownload {
        NewDownload {
            track: Track {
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
            },
            track_no: Some(1),
            album_artist: Some("A".into()),
            collection: Some("album:X".into()),
        }
    }

    #[test]
    fn queue_lifecycle() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            assert_eq!(enqueue(c, &[item("a"), item("b"), item("c")], "m4a")?, 3);
            // Already queued: ignored.
            assert_eq!(enqueue(c, &[item("a")], "m4a")?, 0);

            let jobs = claim(c, 2)?;
            assert_eq!(
                jobs.iter()
                    .map(|j| j.track.video_id.as_str())
                    .collect::<Vec<_>>(),
                ["a", "b"]
            );
            assert_eq!(jobs[0].track_no, Some(1));
            set_progress(c, jobs[0].id, 50, Some(100))?;
            complete(c, jobs[0].id, "a", "/m/a.m4a")?;
            fail(c, jobs[1].id, "boom")?;

            // Downloaded: never queued again.
            assert_eq!(enqueue(c, &[item("a")], "m4a")?, 0);
            assert_eq!(downloaded_ids(c)?, ["a"]);

            // A crash leaves "c" running; startup puts it back.
            let c_job = claim(c, 5)?;
            assert_eq!(c_job.len(), 1);
            assert_eq!(reset_running(c)?, 1);

            pause(c, None)?;
            assert!(claim(c, 5)?.is_empty());
            resume(c, None)?; // Also retries the failed "b".
            let again = claim(c, 5)?;
            assert_eq!(again.len(), 2);

            let listed = list(c, 10)?;
            assert_eq!(listed.last().map(|j| j.status), Some(DownloadStatus::Done));
            assert_eq!(
                listed.last().and_then(|j| j.path.clone()).as_deref(),
                Some("/m/a.m4a")
            );

            cancel(c, &[again[0].id])?;
            assert_eq!(list(c, 10)?.len(), 2);
            assert_eq!(remove_download(c, "a")?.as_deref(), Some("/m/a.m4a"));
            assert!(downloaded_ids(c)?.is_empty());
            Ok(())
        })
        .unwrap();
    }
}
