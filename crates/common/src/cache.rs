//! Key-value cache contract for API responses. Implemented by `sonora-library`
//! over the `api_cache` table; crates that fetch remote data depend only on this.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheEntry {
    pub value: Vec<u8>,
    /// Unix seconds when the value was fetched.
    pub fetched_at: i64,
    pub ttl_s: i64,
}

impl CacheEntry {
    pub fn is_fresh(&self, now: i64) -> bool {
        now < self.fetched_at + self.ttl_s
    }
}

pub trait KvCache: Send + Sync {
    fn get(&self, key: &str) -> Option<CacheEntry>;
    /// Stores a value. Implementations may write asynchronously.
    fn put(&self, key: &str, value: Vec<u8>, ttl_s: i64);
}

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// In-memory implementation for tests and as a fallback when the DB is unavailable.
#[derive(Default)]
pub struct MemoryCache {
    map: Mutex<HashMap<String, CacheEntry>>,
}

impl MemoryCache {
    /// Inserts an entry with an explicit fetch time (tests use it to simulate age).
    pub fn insert(&self, key: &str, entry: CacheEntry) {
        if let Ok(mut m) = self.map.lock() {
            m.insert(key.to_owned(), entry);
        }
    }
}

impl KvCache for MemoryCache {
    fn get(&self, key: &str) -> Option<CacheEntry> {
        self.map.lock().ok()?.get(key).cloned()
    }

    fn put(&self, key: &str, value: Vec<u8>, ttl_s: i64) {
        self.insert(
            key,
            CacheEntry {
                value,
                fetched_at: unix_now(),
                ttl_s,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freshness() {
        let e = CacheEntry {
            value: vec![],
            fetched_at: 100,
            ttl_s: 10,
        };
        assert!(e.is_fresh(109));
        assert!(!e.is_fresh(110));
    }

    #[test]
    fn memory_cache_roundtrip() {
        let c = MemoryCache::default();
        c.put("k", b"v".to_vec(), 60);
        assert_eq!(c.get("k").unwrap().value, b"v");
        assert!(c.get("missing").is_none());
    }
}
