//! Audio cache: complete files `<id>.<ext>` and head-only partials
//! `<id>.<ext>.part` (the first seconds, for instant starts). The index lives in
//! memory and is flushed to `index.json` periodically — never one SQLite write
//! per access.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sonora_common::cache::unix_now;

use crate::{Error, Result};

/// Head size for prefetch: ~16 s at 128 kbps AAC.
pub const HEAD_BYTES: usize = 256 * 1024;
pub const DEFAULT_LIMIT: u64 = 2 * 1024 * 1024 * 1024;
/// Eviction frees space down to this fraction of the limit.
const EVICT_TO: f64 = 0.9;
const INDEX_FILE: &str = "index.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Entry {
    ext: String,
    size: u64,
    complete: bool,
    last_access: i64,
    /// Seconds added to `last_access` when ranking for eviction (likes, plays).
    bonus: i64,
    /// Size of the whole file the head belongs to: a head is only reused for
    /// a stream of the same size (the same file, not another variant).
    #[serde(default)]
    total: Option<u64>,
}

#[derive(Default, Serialize, Deserialize)]
struct Index {
    entries: HashMap<String, Entry>,
    #[serde(skip)]
    dirty: bool,
}

pub struct AudioCache {
    dir: PathBuf,
    limit: Mutex<Option<u64>>,
    index: Mutex<Index>,
    /// Entries in use (playing): never evicted.
    pinned: Mutex<HashSet<String>>,
}

/// Only `[A-Za-z0-9_-]` ids are cached (YouTube ids); anything else is rejected
/// so a crafted id can't escape the cache directory.
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn valid_ext(ext: &str) -> bool {
    !ext.is_empty() && ext.len() <= 5 && ext.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl AudioCache {
    /// Opens (creating) the cache in `dir`. `limit` in bytes; `None` = unlimited.
    pub fn open(dir: &Path, limit: Option<u64>) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let mut index: Index = std::fs::read(dir.join(INDEX_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        // Drop entries whose files vanished (manual deletion, crash).
        index.entries.retain(|id, e| {
            let name = if e.complete {
                format!("{id}.{}", e.ext)
            } else {
                format!("{id}.{}.part", e.ext)
            };
            dir.join(name).is_file()
        });
        Ok(Self {
            dir: dir.to_owned(),
            limit: Mutex::new(limit),
            index: Mutex::new(index),
            pinned: Mutex::default(),
        })
    }

    fn file(&self, id: &str, ext: &str, complete: bool) -> PathBuf {
        if complete {
            self.dir.join(format!("{id}.{ext}"))
        } else {
            self.dir.join(format!("{id}.{ext}.part"))
        }
    }

    pub fn set_limit(&self, limit: Option<u64>) {
        if let Ok(mut l) = self.limit.lock() {
            *l = limit;
        }
        self.evict();
    }

    fn touch(&self, id: &str) {
        if let Ok(mut idx) = self.index.lock()
            && let Some(e) = idx.entries.get_mut(id)
        {
            e.last_access = unix_now();
            idx.dirty = true;
        }
    }

    /// Path of the complete cached file, if any (marks it as used).
    pub fn complete_path(&self, id: &str) -> Option<PathBuf> {
        let ext = {
            let idx = self.index.lock().ok()?;
            let e = idx.entries.get(id).filter(|e| e.complete)?;
            e.ext.clone()
        };
        let path = self.file(id, &ext, true);
        if !path.is_file() {
            return None;
        }
        self.touch(id);
        Some(path)
    }

    /// The cached head (or the complete file's first bytes), for instant starts.
    pub fn head(&self, id: &str) -> Option<Vec<u8>> {
        let (ext, complete) = {
            let idx = self.index.lock().ok()?;
            let e = idx.entries.get(id)?;
            (e.ext.clone(), e.complete)
        };
        let bytes = if complete {
            let mut f = std::fs::File::open(self.file(id, &ext, true)).ok()?;
            let mut buf = vec![0u8; HEAD_BYTES];
            let n = std::io::Read::read(&mut f, &mut buf).ok()?;
            buf.truncate(n);
            buf
        } else {
            std::fs::read(self.file(id, &ext, false)).ok()?
        };
        self.touch(id);
        Some(bytes)
    }

    pub fn has_head(&self, id: &str) -> bool {
        self.index.lock().is_ok_and(|i| i.entries.contains_key(id))
    }

    /// Container of the cached entry (`m4a`, `webm`...), if any.
    pub fn ext_of(&self, id: &str) -> Option<String> {
        self.index
            .lock()
            .ok()?
            .entries
            .get(id)
            .map(|e| e.ext.clone())
    }

    /// Like [`head`](Self::head), only when the entry is in the `ext`
    /// container: the head of an older Opus download must never seed an AAC
    /// stream.
    pub fn head_as(&self, id: &str, ext: &str, total: Option<u64>) -> Option<Vec<u8>> {
        let matches = {
            let idx = self.index.lock().ok()?;
            let e = idx.entries.get(id)?;
            // YouTube serves variants of one format (e.g. "DRC") with other
            // bytes: splicing a head from one into another corrupts the audio.
            e.ext == ext && (total.is_none() || e.total == total)
        };
        if !matches {
            return None;
        }
        self.head(id)
    }

    /// Like [`complete_path`](Self::complete_path), only in the `ext` container.
    pub fn complete_path_as(&self, id: &str, ext: &str) -> Option<PathBuf> {
        if self.ext_of(id).as_deref() != Some(ext) {
            return None;
        }
        self.complete_path(id)
    }

    fn insert(
        &self,
        id: &str,
        ext: &str,
        bytes: &[u8],
        complete: bool,
        total: Option<u64>,
    ) -> Result<()> {
        if !valid_id(id) || !valid_ext(ext) {
            return Err(Error::Invalid(format!("bad cache key {id}.{ext}")));
        }
        let path = self.file(id, ext, complete);
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, &path)?;
        if complete {
            let _ = std::fs::remove_file(self.file(id, ext, false));
        }
        if let Ok(mut idx) = self.index.lock() {
            let bonus = idx.entries.get(id).map_or(0, |e| e.bonus);
            idx.entries.insert(
                id.to_owned(),
                Entry {
                    ext: ext.to_owned(),
                    size: bytes.len() as u64,
                    complete,
                    last_access: unix_now(),
                    bonus,
                    total,
                },
            );
            idx.dirty = true;
        }
        self.evict();
        Ok(())
    }

    /// Stores the first bytes of a track of `total` bytes. Does nothing when
    /// the same file is already cached; replaces another container or variant.
    pub fn store_head(&self, id: &str, ext: &str, bytes: &[u8], total: Option<u64>) -> Result<()> {
        let same = self.index.lock().is_ok_and(|i| {
            i.entries
                .get(id)
                .is_some_and(|e| e.ext == ext && (e.complete || e.total == total))
        });
        if same {
            return Ok(());
        }
        self.insert(id, ext, &bytes[..bytes.len().min(HEAD_BYTES)], false, total)
    }

    /// Stores a fully downloaded track, replacing its head.
    pub fn store_complete(&self, id: &str, ext: &str, bytes: &[u8]) -> Result<()> {
        self.insert(id, ext, bytes, true, Some(bytes.len() as u64))
    }

    /// Ranking bonus in seconds (e.g. liked tracks survive longer).
    pub fn set_bonus(&self, id: &str, bonus_s: i64) {
        if let Ok(mut idx) = self.index.lock()
            && let Some(e) = idx.entries.get_mut(id)
        {
            e.bonus = bonus_s;
            idx.dirty = true;
        }
    }

    pub fn pin(&self, id: &str) {
        if let Ok(mut p) = self.pinned.lock() {
            p.insert(id.to_owned());
        }
    }

    pub fn unpin(&self, id: &str) {
        if let Ok(mut p) = self.pinned.lock() {
            p.remove(id);
        }
    }

    pub fn total_size(&self) -> u64 {
        self.index
            .lock()
            .map_or(0, |i| i.entries.values().map(|e| e.size).sum())
    }

    /// Removes least-valuable entries until under the limit.
    pub fn evict(&self) {
        let Some(limit) = self.limit.lock().ok().and_then(|l| *l) else {
            return;
        };
        let pinned = self.pinned.lock().map(|p| p.clone()).unwrap_or_default();
        let mut removed = Vec::new();
        if let Ok(mut idx) = self.index.lock() {
            let mut total: u64 = idx.entries.values().map(|e| e.size).sum();
            if total <= limit {
                return;
            }
            let target = (limit as f64 * EVICT_TO) as u64;
            let mut ranked: Vec<(String, i64, u64, String, bool)> = idx
                .entries
                .iter()
                .filter(|(id, _)| !pinned.contains(*id))
                .map(|(id, e)| {
                    (
                        id.clone(),
                        e.last_access + e.bonus,
                        e.size,
                        e.ext.clone(),
                        e.complete,
                    )
                })
                .collect();
            ranked.sort_by_key(|r| r.1);
            for (id, _, size, ext, complete) in ranked {
                if total <= target {
                    break;
                }
                idx.entries.remove(&id);
                total = total.saturating_sub(size);
                removed.push(self.file(&id, &ext, complete));
            }
            idx.dirty = true;
        }
        for path in removed {
            if let Err(e) = std::fs::remove_file(&path) {
                tracing::debug!(path = %path.display(), "cache eviction: {e}");
            }
        }
    }

    /// Deletes everything (settings → storage → clear).
    pub fn clear(&self) -> Result<()> {
        let pinned = self.pinned.lock().map(|p| p.clone()).unwrap_or_default();
        let paths: Vec<PathBuf> = {
            let mut idx = self
                .index
                .lock()
                .map_err(|_| Error::Invalid("poisoned".into()))?;
            let ids: Vec<String> = idx
                .entries
                .keys()
                .filter(|id| !pinned.contains(*id))
                .cloned()
                .collect();
            ids.iter()
                .filter_map(|id| {
                    idx.entries
                        .remove(id)
                        .map(|e| self.file(id, &e.ext, e.complete))
                })
                .collect()
        };
        for p in paths {
            let _ = std::fs::remove_file(p);
        }
        self.flush()
    }

    /// Writes the index if it changed.
    pub fn flush(&self) -> Result<()> {
        let json = {
            let mut idx = self
                .index
                .lock()
                .map_err(|_| Error::Invalid("poisoned".into()))?;
            if !idx.dirty {
                return Ok(());
            }
            idx.dirty = false;
            serde_json::to_vec(&*idx)?
        };
        let tmp = self.dir.join("index.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(tmp, self.dir.join(INDEX_FILE))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cache(limit: Option<u64>) -> (tempfile::TempDir, AudioCache) {
        let dir = tempfile::tempdir().unwrap();
        let c = AudioCache::open(dir.path(), limit).unwrap();
        (dir, c)
    }

    #[test]
    fn head_then_complete() {
        let (_d, c) = cache(None);
        c.store_head("abc", "m4a", &vec![1u8; 300_000], Some(900_000))
            .unwrap();
        assert_eq!(c.head("abc").unwrap().len(), HEAD_BYTES);
        assert!(c.complete_path("abc").is_none());
        c.store_complete("abc", "m4a", &vec![2u8; 500_000]).unwrap();
        let p = c.complete_path("abc").unwrap();
        assert_eq!(std::fs::read(p).unwrap().len(), 500_000);
        assert_eq!(
            c.head("abc").unwrap()[0],
            2,
            "head now comes from the full file"
        );
        assert!(!c.dir.join("abc.m4a.part").exists());
    }

    #[test]
    fn heads_are_only_reused_for_the_same_file() {
        let (_d, c) = cache(None);
        c.store_head("v", "webm", &[1u8; 1000], Some(5000)).unwrap();
        // Another container (Opus head, AAC stream): not reused, replaced.
        assert!(c.head_as("v", "m4a", Some(8000)).is_none());
        c.store_head("v", "m4a", &[2u8; 1000], Some(8000)).unwrap();
        assert_eq!(c.head_as("v", "m4a", Some(8000)).unwrap()[0], 2);
        // Same container, other variant of the file (different size).
        assert!(c.head_as("v", "m4a", Some(7999)).is_none());
        c.store_head("v", "m4a", &[3u8; 1000], Some(7999)).unwrap();
        assert_eq!(c.head_as("v", "m4a", Some(7999)).unwrap()[0], 3);
    }

    #[test]
    fn index_survives_reopen_and_drops_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        {
            let c = AudioCache::open(dir.path(), None).unwrap();
            c.store_complete("a", "m4a", b"xx").unwrap();
            c.store_complete("b", "m4a", b"yy").unwrap();
            c.flush().unwrap();
        }
        std::fs::remove_file(dir.path().join("b.m4a")).unwrap();
        let c = AudioCache::open(dir.path(), None).unwrap();
        assert!(c.complete_path("a").is_some());
        assert!(c.complete_path("b").is_none());
    }

    #[test]
    fn evicts_least_recent_but_respects_bonus_and_pins() {
        let (_d, c) = cache(Some(1_000));
        c.store_complete("old", "m4a", &[0; 300]).unwrap();
        c.store_complete("liked", "m4a", &[0; 300]).unwrap();
        c.store_complete("playing", "m4a", &[0; 300]).unwrap();
        {
            let mut idx = c.index.lock().unwrap();
            for (i, id) in ["old", "liked", "playing"].iter().enumerate() {
                idx.entries.get_mut(*id).unwrap().last_access = 100 + i as i64;
            }
        }
        c.set_bonus("liked", 1_000_000);
        c.pin("playing");
        c.store_complete("new", "m4a", &[0; 300]).unwrap();
        assert!(c.complete_path("old").is_none(), "oldest evicted");
        assert!(c.complete_path("liked").is_some());
        assert!(c.complete_path("playing").is_some());
        assert!(c.total_size() <= 1_000);
    }

    #[test]
    fn rejects_path_traversal() {
        let (_d, c) = cache(None);
        assert!(c.store_complete("../evil", "m4a", b"x").is_err());
        assert!(c.store_complete("ok", "m4a/../x", b"x").is_err());
    }
}
