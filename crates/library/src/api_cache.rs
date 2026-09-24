//! `api_cache` table as a [`KvCache`]: parsed API responses keyed by endpoint
//! and normalized parameters. Expired entries stay available for
//! stale-while-revalidate and are purged only after a grace period.

use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension};
use sonora_common::cache::{CacheEntry, KvCache, unix_now};

use crate::{Database, Result};

/// How long an expired entry is kept for stale-while-revalidate.
pub const STALE_GRACE_S: i64 = 7 * 24 * 3600;

pub struct ApiCache {
    db: Arc<Database>,
}

impl ApiCache {
    pub fn new(db: Arc<Database>) -> Self {
        Self { db }
    }
}

pub fn get(conn: &Connection, key: &str) -> Result<Option<CacheEntry>> {
    let mut stmt =
        conn.prepare_cached("SELECT value, fetched_at, ttl_s FROM api_cache WHERE key = ?1")?;
    Ok(stmt
        .query_row([key], |r| {
            Ok(CacheEntry {
                value: r.get(0)?,
                fetched_at: r.get(1)?,
                ttl_s: r.get(2)?,
            })
        })
        .optional()?)
}

pub fn put(conn: &Connection, key: &str, value: &[u8], fetched_at: i64, ttl_s: i64) -> Result<()> {
    let mut stmt = conn.prepare_cached(
        "INSERT INTO api_cache (key, value, fetched_at, ttl_s) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value,
           fetched_at = excluded.fetched_at, ttl_s = excluded.ttl_s",
    )?;
    stmt.execute((key, value, fetched_at, ttl_s))?;
    Ok(())
}

/// Deletes entries expired for longer than the grace period. Returns how many.
pub fn purge_expired(conn: &Connection, now: i64) -> Result<usize> {
    Ok(conn.execute(
        "DELETE FROM api_cache WHERE fetched_at + ttl_s + ?1 < ?2",
        (STALE_GRACE_S, now),
    )?)
}

impl KvCache for ApiCache {
    fn get(&self, key: &str) -> Option<CacheEntry> {
        self.db
            .read(|c| get(c, key))
            .inspect_err(|e| tracing::warn!(key, "api cache read failed: {e}"))
            .ok()
            .flatten()
    }

    fn put(&self, key: &str, value: Vec<u8>, ttl_s: i64) {
        let key = key.to_owned();
        let now = unix_now();
        self.db
            .write_detached(move |c| put(c, &key, &value, now, ttl_s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_purge() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("sonora.db")).unwrap());
        db.write_blocking(|c| {
            put(c, "fresh", b"a", 1_000, 60)?;
            put(c, "stale", b"b", 1_000, 60)?;
            put(c, "stale", b"c", 1_000, 60)?; // upsert
            Ok(())
        })
        .unwrap();
        let e = db.read(|c| get(c, "stale")).unwrap().unwrap();
        assert_eq!(e.value, b"c");
        // Just past expiry: kept. Past the grace period: purged.
        assert_eq!(db.write_blocking(|c| purge_expired(c, 1_061)).unwrap(), 0);
        let purged = db
            .write_blocking(|c| purge_expired(c, 1_061 + STALE_GRACE_S))
            .unwrap();
        assert_eq!(purged, 2);
    }

    #[test]
    fn kv_cache_put_is_visible_after_write_queue_drains() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("sonora.db")).unwrap());
        let cache = ApiCache::new(db.clone());
        cache.put("k", b"v".to_vec(), 600);
        // Writes are ordered: a blocking write after the detached one waits for it.
        db.write_blocking(|_| Ok(())).unwrap();
        let e = cache.get("k").unwrap();
        assert_eq!(e.value, b"v");
        assert!(e.is_fresh(unix_now()));
    }
}
