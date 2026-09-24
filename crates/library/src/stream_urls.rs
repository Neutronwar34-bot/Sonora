//! `stream_urls` table as a [`StreamStore`]: resolved stream URLs survive restarts
//! until they expire.

use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension};
use sonora_common::cache::unix_now;
use sonora_common::stream::{ResolvedStream, StreamStore};

use crate::{Database, Result};

pub fn get(conn: &Connection, video_id: &str, format: &str) -> Result<Option<ResolvedStream>> {
    let mut stmt = conn.prepare_cached(
        "SELECT data FROM stream_urls WHERE video_id = ?1 AND format = ?2 AND expires_at > ?3",
    )?;
    let data: Option<String> = stmt
        .query_row((video_id, format, unix_now()), |r| r.get(0))
        .optional()?;
    Ok(data.and_then(|d| serde_json::from_str(&d).ok()))
}

pub fn put(conn: &Connection, video_id: &str, format: &str, stream: &ResolvedStream) -> Result<()> {
    let mut stmt = conn.prepare_cached(
        "INSERT INTO stream_urls (video_id, format, data, expires_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(video_id, format) DO UPDATE SET data = excluded.data,
           expires_at = excluded.expires_at",
    )?;
    stmt.execute((
        video_id,
        format,
        serde_json::to_string(stream)?,
        stream.expires_at,
    ))?;
    Ok(())
}

pub fn remove(conn: &Connection, video_id: &str) -> Result<usize> {
    Ok(conn.execute("DELETE FROM stream_urls WHERE video_id = ?1", [video_id])?)
}

pub fn purge_expired(conn: &Connection, now: i64) -> Result<usize> {
    Ok(conn.execute("DELETE FROM stream_urls WHERE expires_at <= ?1", [now])?)
}

pub struct StreamUrls {
    db: Arc<Database>,
}

impl StreamUrls {
    pub fn new(db: Arc<Database>) -> Self {
        Self { db }
    }
}

impl StreamStore for StreamUrls {
    fn get(&self, video_id: &str, format: &str) -> Option<ResolvedStream> {
        self.db
            .read(|c| get(c, video_id, format))
            .inspect_err(|e| tracing::warn!(video_id, "stream url read failed: {e}"))
            .ok()
            .flatten()
    }

    fn put(&self, video_id: &str, format: &str, stream: &ResolvedStream) {
        let (id, fmt, s) = (video_id.to_owned(), format.to_owned(), stream.clone());
        self.db.write_detached(move |c| put(c, &id, &fmt, &s));
    }

    fn remove(&self, video_id: &str) {
        let id = video_id.to_owned();
        self.db.write_detached(move |c| remove(c, &id).map(|_| ()));
    }
}

#[cfg(test)]
mod tests {
    use sonora_common::stream::{Codec, ResolveRoute};

    use super::*;

    fn stream(expires_at: i64) -> ResolvedStream {
        ResolvedStream {
            url: "https://x/videoplayback".into(),
            headers: vec![],
            mime: "audio/mp4".into(),
            codec: Codec::Aac,
            itag: Some(140),
            bitrate: 128_000,
            content_length: Some(1),
            duration_ms: Some(1),
            loudness_db: None,
            expires_at,
            via: ResolveRoute::Innertube("visionos".into()),
        }
    }

    #[test]
    fn stores_until_expiry_and_invalidates() {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&dir.path().join("sonora.db")).unwrap());
        let store = StreamUrls::new(db.clone());
        let now = unix_now();
        store.put("a", "m4a", &stream(now + 3600));
        store.put("b", "m4a", &stream(now - 1));
        db.write_blocking(|_| Ok(())).unwrap();
        assert_eq!(store.get("a", "m4a").unwrap().itag, Some(140));
        assert!(store.get("a", "opus").is_none());
        assert!(store.get("b", "m4a").is_none(), "expired");
        assert_eq!(
            db.write_blocking(move |c| purge_expired(c, now)).unwrap(),
            1
        );
        store.remove("a");
        db.write_blocking(|_| Ok(())).unwrap();
        assert!(store.get("a", "m4a").is_none());
    }
}
