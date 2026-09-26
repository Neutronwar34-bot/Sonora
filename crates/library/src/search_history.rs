//! `search_history`: what the user searched for, newest first
//! (`last_used_at` in Unix milliseconds).

use rusqlite::Connection;

use crate::Result;

/// Longer queries are not worth remembering.
const MAX_LEN: usize = 200;
/// Oldest entries beyond this are forgotten.
const KEEP: i64 = 500;

/// `last_used_at` is in milliseconds, so searches in the same second keep their order.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Now, or just after the newest entry: two searches in the same millisecond
/// still keep their order.
fn next_stamp(conn: &Connection) -> Result<i64> {
    let newest: i64 = conn
        .prepare_cached("SELECT coalesce(max(last_used_at), 0) FROM search_history")?
        .query_row([], |r| r.get(0))?;
    Ok(now_ms().max(newest + 1))
}

pub fn record(conn: &Connection, query: &str) -> Result<()> {
    let q = query.split_whitespace().collect::<Vec<_>>().join(" ");
    if q.is_empty() || q.chars().count() > MAX_LEN {
        return Ok(());
    }
    conn.prepare_cached(
        "INSERT INTO search_history (query, last_used_at) VALUES (?1, ?2)
         ON CONFLICT(query) DO UPDATE SET last_used_at = excluded.last_used_at, uses = uses + 1",
    )?
    .execute((&q, next_stamp(conn)?))?;
    conn.prepare_cached(
        "DELETE FROM search_history WHERE query NOT IN
           (SELECT query FROM search_history ORDER BY last_used_at DESC LIMIT ?1)",
    )?
    .execute([KEEP])?;
    Ok(())
}

/// Recent queries starting with `prefix` (case-insensitive), newest first.
pub fn recent(conn: &Connection, prefix: &str, limit: u32) -> Result<Vec<String>> {
    let pattern = format!(
        "{}%",
        prefix
            .trim()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let mut stmt = conn.prepare_cached(
        "SELECT query FROM search_history WHERE query LIKE ?1 ESCAPE '\\'
          ORDER BY last_used_at DESC, rowid DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map((pattern, limit.min(200)), |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn remove(conn: &Connection, query: &str) -> Result<()> {
    conn.prepare_cached("DELETE FROM search_history WHERE query = ?1")?
        .execute([query])?;
    Ok(())
}

pub fn clear(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM search_history", [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[test]
    fn records_dedupes_and_filters_by_prefix() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            record(c, "daft  punk")?;
            record(c, "Bad Bunny")?;
            record(c, "   ")?;
            record(c, "100%_real")?;
            c.execute(
                "UPDATE search_history SET last_used_at = 1 WHERE query = 'daft punk'",
                [],
            )?;
            record(c, "daft punk")
        })
        .unwrap();
        assert_eq!(
            db.read(|c| recent(c, "", 10)).unwrap(),
            ["daft punk", "100%_real", "Bad Bunny"]
        );
        assert_eq!(db.read(|c| recent(c, "BAD", 10)).unwrap(), ["Bad Bunny"]);
        // LIKE wildcards in the prefix are literal.
        assert_eq!(db.read(|c| recent(c, "100%_", 10)).unwrap(), ["100%_real"]);
        assert!(db.read(|c| recent(c, "_", 10)).unwrap().is_empty());
        let uses: i64 = db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT uses FROM search_history WHERE query = 'daft punk'",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(uses, 2);
        db.write_blocking(|c| remove(c, "Bad Bunny")).unwrap();
        assert_eq!(db.read(|c| recent(c, "", 10)).unwrap().len(), 2);
        db.write_blocking(|c| clear(c)).unwrap();
        assert!(db.read(|c| recent(c, "", 10)).unwrap().is_empty());
    }
}
