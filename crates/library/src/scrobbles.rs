//! `scrobble_queue` table: listens waiting to be sent, per service. Payloads
//! are opaque JSON here (the integrations crate owns their shape).

use rusqlite::Connection;
use sonora_common::cache::unix_now;

use crate::Result;

/// Queued listens older than this are dropped (the services refuse them anyway).
pub const MAX_AGE_S: i64 = 14 * 24 * 3600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Queued {
    pub id: i64,
    pub payload: String,
    pub attempts: i64,
}

pub fn push(conn: &Connection, service: &str, payload: &str) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO scrobble_queue (service, payload, created_at) VALUES (?1, ?2, ?3)",
    )?
    .execute((service, payload, unix_now()))?;
    Ok(())
}

/// Drops entries too old to be accepted.
pub fn purge_old(conn: &Connection) -> Result<usize> {
    Ok(conn
        .prepare_cached("DELETE FROM scrobble_queue WHERE created_at < ?1")?
        .execute([unix_now() - MAX_AGE_S])?)
}

/// Oldest first.
pub fn pending(conn: &Connection, service: &str, limit: usize) -> Result<Vec<Queued>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, payload, attempts FROM scrobble_queue WHERE service = ?1 ORDER BY id LIMIT ?2",
    )?;
    let rows = stmt.query_map((service, limit as i64), |r| {
        Ok(Queued {
            id: r.get(0)?,
            payload: r.get(1)?,
            attempts: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn count(conn: &Connection, service: &str) -> Result<i64> {
    Ok(conn
        .prepare_cached("SELECT count(*) FROM scrobble_queue WHERE service = ?1")?
        .query_row([service], |r| r.get(0))?)
}

pub fn remove(conn: &Connection, ids: &[i64]) -> Result<()> {
    let mut stmt = conn.prepare_cached("DELETE FROM scrobble_queue WHERE id = ?1")?;
    for id in ids {
        stmt.execute([id])?;
    }
    Ok(())
}

/// A failed attempt; entries that keep failing are eventually dropped.
pub fn failed(conn: &Connection, ids: &[i64], error: &str, max_attempts: i64) -> Result<()> {
    let mut stmt = conn.prepare_cached(
        "UPDATE scrobble_queue SET attempts = attempts + 1, last_error = ?2 WHERE id = ?1",
    )?;
    for id in ids {
        stmt.execute((id, error))?;
    }
    conn.prepare_cached("DELETE FROM scrobble_queue WHERE attempts >= ?1")?
        .execute([max_attempts])?;
    Ok(())
}

/// Everything queued for a service (on disconnect).
pub fn clear(conn: &Connection, service: &str) -> Result<()> {
    conn.prepare_cached("DELETE FROM scrobble_queue WHERE service = ?1")?
        .execute([service])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[test]
    fn queue_order_retries_and_expiry() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            push(c, "lastfm", "a")?;
            push(c, "lastfm", "b")?;
            push(c, "listenbrainz", "c")?;
            // Older than two weeks: purged.
            c.execute(
                "INSERT INTO scrobble_queue (service, payload, created_at) VALUES ('lastfm', 'old', 1)",
                [],
            )?;
            assert_eq!(purge_old(c)?, 1);
            Ok(())
        })
        .unwrap();
        let q = db.read(|c| pending(c, "lastfm", 10)).unwrap();
        assert_eq!(
            q.iter().map(|x| x.payload.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        let (a, b) = (q[0].id, q[1].id);
        db.write_blocking(move |c| {
            failed(c, &[a], "offline", 2)?;
            remove(c, &[b])
        })
        .unwrap();
        let q = db.read(|c| pending(c, "lastfm", 10)).unwrap();
        assert_eq!((q.len(), q[0].attempts), (1, 1));
        // A second failure reaches the limit.
        db.write_blocking(move |c| failed(c, &[a], "offline", 2))
            .unwrap();
        assert_eq!(db.read(|c| count(c, "lastfm")).unwrap(), 0);
        db.write_blocking(|c| clear(c, "listenbrainz")).unwrap();
        assert_eq!(db.read(|c| count(c, "listenbrainz")).unwrap(), 0);
    }
}
