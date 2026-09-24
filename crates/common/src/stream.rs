//! Resolved audio streams and the contract for persisting them (`stream_urls`).

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    Aac,
    Opus,
    Other,
}

/// Which path produced a stream URL.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case", tag = "route", content = "client")]
pub enum ResolveRoute {
    Cache,
    Innertube(String),
    YtDlp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedStream {
    pub url: String,
    /// Headers to send with every audio request (from yt-dlp or the client UA).
    pub headers: Vec<(String, String)>,
    pub mime: String,
    pub codec: Codec,
    pub itag: Option<u32>,
    pub bitrate: u32,
    pub content_length: Option<u64>,
    pub duration_ms: Option<u64>,
    pub loudness_db: Option<f32>,
    /// Unix seconds after which the URL stops working.
    pub expires_at: i64,
    pub via: ResolveRoute,
}

/// Persistent store for resolved streams, keyed by video id and format family
/// ("m4a" or "opus"). Implemented by `sonora-library` over `stream_urls`.
pub trait StreamStore: Send + Sync {
    fn get(&self, video_id: &str, format: &str) -> Option<ResolvedStream>;
    fn put(&self, video_id: &str, format: &str, stream: &ResolvedStream);
    fn remove(&self, video_id: &str);
}
