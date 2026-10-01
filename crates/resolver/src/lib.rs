//! Stream resolver: `video_id` → direct audio URL (see `docs/specs/stream-resolver.md`).
//! Order: URL cache → Innertube `player` (clients from `innertube-clients.json`)
//! → yt-dlp.

pub mod health;
pub mod innertube;
pub mod ytdlp;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use serde_json::Value;
use sonora_common::cache::unix_now;
use sonora_common::stream::{ResolveRoute, ResolvedStream, StreamStore};
use tokio::sync::Semaphore;

use crate::health::{Clock, Health, RouteStats, SystemClock};
use crate::innertube::{PlayerClient, PlayerFailure, VideoStream, parse_player, parse_video};
use crate::ytdlp::YtDlp;

/// A cached URL is reused only if it stays valid for at least this long.
const MIN_REMAINING_S: i64 = 30 * 60;
const PREFETCH_CONCURRENCY: usize = 2;
/// How long a client stays skipped for a video whose URL it gave was refused.
const REFUSED_FOR_S: u64 = 3600;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioPrefs {
    /// F2+: prefer Opus (251) over AAC.
    pub prefer_opus: bool,
    /// Data saver: AAC 48 kbps (itag 139) when available.
    pub low_bitrate: bool,
}

impl AudioPrefs {
    /// Format family used as cache key.
    pub fn family(&self) -> &'static str {
        match (self.prefer_opus, self.low_bitrate) {
            (_, true) => "m4a-low",
            (true, false) => "opus",
            (false, false) => "m4a",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ResolveError {
    #[error(transparent)]
    Common(#[from] sonora_common::Error),
    #[error("network error: {0}")]
    Network(String),
    #[error("video not playable: {0}")]
    Unplayable(String),
    #[error("yt-dlp: {0}")]
    YtDlp(String),
    #[error("no route could resolve the stream: {0}")]
    NoRoute(String),
}

/// Kept for symmetry with the other crates.
pub type Error = ResolveError;
pub type Result<T> = std::result::Result<T, ResolveError>;

pub struct Resolver {
    http: reqwest::Client,
    clients: Vec<PlayerClient>,
    locale: RwLock<(String, String)>,
    /// Visitor id per Innertube host.
    visitors: tokio::sync::Mutex<HashMap<String, String>>,
    memory: Mutex<HashMap<(String, &'static str), ResolvedStream>>,
    /// Clients whose URLs googlevideo refused (403) mid-stream, per video,
    /// with the unix second until which they are skipped for it.
    refused: Mutex<HashMap<String, Vec<(String, u64)>>>,
    /// Video-only streams by (video id, max height), memory only.
    videos: Mutex<HashMap<(String, u32), VideoStream>>,
    store: Option<Arc<dyn StreamStore>>,
    health: Mutex<Health>,
    clock: Arc<dyn Clock>,
    ytdlp: Option<Arc<YtDlp>>,
    /// Diagnostics/tests: skip the fast path.
    force_fallback: AtomicBool,
}

impl Resolver {
    /// `player_clients` is the raw `player` array of `innertube-clients.json`.
    pub fn new(
        http: reqwest::Client,
        player_clients: &[Value],
        store: Option<Arc<dyn StreamStore>>,
        ytdlp: Option<Arc<YtDlp>>,
    ) -> Self {
        let clients = player_clients
            .iter()
            .filter_map(|c| {
                serde_json::from_value::<PlayerClient>(c.clone())
                    .inspect_err(|e| tracing::warn!("ignoring invalid player client: {e}"))
                    .ok()
            })
            .collect();
        Self {
            http,
            clients,
            locale: RwLock::new(("es".into(), "US".into())),
            visitors: tokio::sync::Mutex::default(),
            memory: Mutex::default(),
            refused: Mutex::default(),
            videos: Mutex::default(),
            store,
            health: Mutex::default(),
            clock: Arc::new(SystemClock::default()),
            ytdlp,
            force_fallback: AtomicBool::new(false),
        }
    }

    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    pub fn set_locale(&self, hl: &str, gl: &str) {
        if let Ok(mut l) = self.locale.write() {
            *l = (hl.to_owned(), gl.to_owned());
        }
    }

    pub fn set_force_fallback(&self, on: bool) {
        self.force_fallback.store(on, Ordering::Relaxed);
    }

    pub fn ytdlp(&self) -> Option<&Arc<YtDlp>> {
        self.ytdlp.as_ref()
    }

    pub fn routes(&self) -> Vec<RouteStats> {
        let now = self.clock.now_s();
        self.health
            .lock()
            .map(|h| h.snapshot(now))
            .unwrap_or_default()
    }

    fn cached(&self, video_id: &str, family: &'static str) -> Option<ResolvedStream> {
        let now = unix_now();
        let valid = |s: &ResolvedStream| s.expires_at - now > MIN_REMAINING_S;
        let key = (video_id.to_owned(), family);
        if let Some(s) = self.memory.lock().ok()?.get(&key).filter(|s| valid(s)) {
            return Some(s.clone());
        }
        let s = self.store.as_ref()?.get(video_id, family).filter(valid)?;
        if let Ok(mut m) = self.memory.lock() {
            m.insert(key, s.clone());
        }
        Some(s)
    }

    fn remember(&self, video_id: &str, family: &'static str, stream: &ResolvedStream) {
        if let Ok(mut m) = self.memory.lock() {
            m.insert((video_id.to_owned(), family), stream.clone());
        }
        if let Some(store) = &self.store {
            store.put(video_id, family, stream);
        }
    }

    /// Forgets a URL (e.g. after a 403) so the next `resolve` fetches a new one.
    pub fn invalidate(&self, video_id: &str) {
        if let Ok(mut m) = self.memory.lock() {
            m.retain(|(id, _), _| id != video_id);
        }
        if let Some(store) = &self.store {
            store.remove(video_id);
        }
    }

    /// googlevideo refused this video's URL mid-stream (403): forget it, and
    /// skip the client that produced it for this video for an hour (other
    /// clients, or yt-dlp, give a URL that plays to the end). The client
    /// also gets a strike in the health stats, so a client that keeps
    /// failing is skipped for every video.
    pub fn report_refused(&self, video_id: &str) {
        let client = self.memory.lock().ok().and_then(|m| {
            m.iter()
                .filter(|((id, _), _)| id == video_id)
                .find_map(|(_, s)| match &s.via {
                    ResolveRoute::Innertube(c) => Some(c.clone()),
                    _ => None,
                })
        });
        self.invalidate(video_id);
        let Some(client) = client else { return };
        let now = self.clock.now_s();
        if let Ok(mut r) = self.refused.lock() {
            r.retain(|_, list| {
                list.retain(|(_, until)| *until > now);
                !list.is_empty()
            });
            r.entry(video_id.to_owned())
                .or_default()
                .push((client.clone(), now + REFUSED_FOR_S));
        }
        tracing::warn!(
            video_id,
            client,
            "stream refused mid-way: trying another client"
        );
        let names: Vec<String> = self.clients.iter().map(|c| c.name.clone()).collect();
        if let Ok(mut h) = self.health.lock() {
            h.record_client_failure(&client, &names, now);
        }
    }

    fn refused_for(&self, video_id: &str, client: &str, now: u64) -> bool {
        self.refused.lock().is_ok_and(|r| {
            r.get(video_id)
                .is_some_and(|l| l.iter().any(|(c, until)| c == client && *until > now))
        })
    }

    async fn visitor(&self, client: &PlayerClient) -> Option<String> {
        let mut visitors = self.visitors.lock().await;
        if let Some(v) = visitors.get(&client.host) {
            return Some(v.clone());
        }
        let (hl, gl) = self.locale.read().ok()?.clone();
        let res = self
            .http
            .post(client.visitor_url())
            .header("User-Agent", &client.user_agent)
            .json(&serde_json::json!({ "context": client.context(None, &hl, &gl) }))
            .send()
            .await
            .ok()?;
        let json: Value = res.json().await.ok()?;
        let v = json
            .pointer("/responseContext/visitorData")?
            .as_str()?
            .to_owned();
        visitors.insert(client.host.clone(), v.clone());
        Some(v)
    }

    async fn player(
        &self,
        client: &PlayerClient,
        video_id: &str,
    ) -> std::result::Result<Value, reqwest::Error> {
        let visitor = self.visitor(client).await;
        let (hl, gl) = self.locale.read().map(|l| l.clone()).unwrap_or_default();
        let mut req = self
            .http
            .post(client.player_url())
            .header("User-Agent", &client.user_agent)
            .header("X-YouTube-Client-Name", client.client_name_id.to_string())
            .header("X-YouTube-Client-Version", &client.client_version)
            .header("Origin", format!("https://{}", client.host))
            .json(&client.player_body(video_id, visitor.as_deref(), &hl, &gl));
        if let Some(v) = &visitor {
            req = req.header("X-Goog-Visitor-Id", v);
        }
        req.send().await?.error_for_status()?.json().await
    }

    async fn fast_path(
        &self,
        video_id: &str,
        prefs: &AudioPrefs,
    ) -> Result<Option<ResolvedStream>> {
        let names: Vec<String> = self.clients.iter().map(|c| c.name.clone()).collect();
        for client in &self.clients {
            let now = self.clock.now_s();
            let usable = self
                .health
                .lock()
                .map(|h| h.client_usable(&client.name, now))
                .unwrap_or(true);
            if !usable || self.refused_for(video_id, &client.name, now) {
                continue;
            }
            let started = Instant::now();
            let outcome = match self.player(client, video_id).await {
                Ok(json) => parse_player(&json, prefs, client, unix_now()),
                Err(e) if e.is_connect() || e.is_timeout() => {
                    // Offline: don't blame the client, and no other route will do better.
                    return Err(ResolveError::Network(e.to_string()));
                }
                Err(e) => Err(PlayerFailure::Client(e.to_string())),
            };
            match outcome {
                Ok(stream) => {
                    if let Ok(mut h) = self.health.lock() {
                        h.record_success(&client.name, started.elapsed());
                    }
                    return Ok(Some(stream));
                }
                Err(PlayerFailure::Video(reason)) => return Err(ResolveError::Unplayable(reason)),
                Err(PlayerFailure::Ambiguous(reason)) => {
                    tracing::debug!(client = client.name, video_id, reason, "ambiguous failure");
                }
                Err(PlayerFailure::Client(reason)) => {
                    tracing::debug!(
                        client = client.name,
                        video_id,
                        reason,
                        "innertube client failed"
                    );
                    if let Ok(mut h) = self.health.lock() {
                        h.record_client_failure(&client.name, &names, self.clock.now_s());
                    }
                    // A bot check may be tied to a stale visitor id.
                    self.visitors.lock().await.remove(&client.host);
                }
            }
        }
        Ok(None)
    }

    /// Resolves `video_id` to a direct audio URL.
    pub async fn resolve(&self, video_id: &str, prefs: &AudioPrefs) -> Result<ResolvedStream> {
        let family = prefs.family();
        if let Some(mut s) = self.cached(video_id, family) {
            s.via = ResolveRoute::Cache;
            return Ok(s);
        }

        let fast_enabled = !self.force_fallback.load(Ordering::Relaxed)
            && self
                .health
                .lock()
                .map(|h| h.fast_path_enabled(self.clock.now_s()))
                .unwrap_or(true);
        if fast_enabled && let Some(stream) = self.fast_path(video_id, prefs).await? {
            self.remember(video_id, family, &stream);
            return Ok(stream);
        }

        let Some(ytdlp) = &self.ytdlp else {
            return Err(ResolveError::NoRoute(
                "fast path failed and yt-dlp is unavailable".into(),
            ));
        };
        let started = Instant::now();
        match ytdlp.resolve(video_id, prefs).await {
            Ok(stream) => {
                if let Ok(mut h) = self.health.lock() {
                    h.record_success("yt-dlp", started.elapsed());
                }
                self.remember(video_id, family, &stream);
                Ok(stream)
            }
            Err(e) => {
                if let Ok(mut h) = self.health.lock() {
                    h.record_route_failure("yt-dlp");
                }
                Err(e)
            }
        }
    }

    /// Resolves a video-only stream (video mode) no taller than `max_height`.
    /// Innertube only: the audio keeps playing from the engine meanwhile.
    pub async fn resolve_video(&self, video_id: &str, max_height: u32) -> Result<VideoStream> {
        let key = (video_id.to_owned(), max_height);
        let now = unix_now();
        if let Ok(v) = self.videos.lock()
            && let Some(s) = v.get(&key)
            && s.expires_at - now > MIN_REMAINING_S
        {
            return Ok(s.clone());
        }
        let mut last = String::from("no client");
        for client in &self.clients {
            let json = match self.player(client, video_id).await {
                Ok(json) => json,
                Err(e) if e.is_connect() || e.is_timeout() => {
                    return Err(ResolveError::Network(e.to_string()));
                }
                Err(e) => {
                    last = e.to_string();
                    continue;
                }
            };
            match parse_video(&json, max_height, client, now) {
                Ok(stream) => {
                    if let Ok(mut v) = self.videos.lock() {
                        v.insert(key, stream.clone());
                    }
                    return Ok(stream);
                }
                Err(PlayerFailure::Video(reason)) => return Err(ResolveError::Unplayable(reason)),
                Err(PlayerFailure::Client(reason) | PlayerFailure::Ambiguous(reason)) => {
                    last = reason;
                }
            }
        }
        Err(ResolveError::NoRoute(format!("video: {last}")))
    }

    /// Forgets a video stream (after a 403).
    pub fn invalidate_video(&self, video_id: &str) {
        if let Ok(mut v) = self.videos.lock() {
            v.retain(|(id, _), _| id != video_id);
        }
    }

    /// Resolves several ids in parallel (at most 2 at a time), filling the cache.
    pub async fn prefetch(self: &Arc<Self>, video_ids: &[String], prefs: AudioPrefs) {
        let permits = Arc::new(Semaphore::new(PREFETCH_CONCURRENCY));
        let mut tasks = tokio::task::JoinSet::new();
        for id in video_ids {
            let (this, permits, id) = (self.clone(), permits.clone(), id.clone());
            tasks.spawn(async move {
                let Ok(_permit) = permits.acquire().await else {
                    return;
                };
                if let Err(e) = this.resolve(&id, &prefs).await {
                    tracing::debug!(video_id = id, "prefetch failed: {e}");
                }
            });
        }
        while tasks.join_next().await.is_some() {}
    }
}

#[cfg(test)]
mod tests {
    use sonora_common::stream::Codec;

    use super::*;

    fn stream(via: ResolveRoute) -> ResolvedStream {
        ResolvedStream {
            url: "https://example.invalid/a".into(),
            headers: Vec::new(),
            mime: "audio/mp4".into(),
            codec: Codec::Aac,
            itag: Some(140),
            bitrate: 128_000,
            content_length: None,
            duration_ms: None,
            loudness_db: None,
            expires_at: unix_now() + 3600,
            via,
        }
    }

    #[test]
    fn a_refused_stream_skips_its_client_for_that_video() {
        let r = Resolver::new(reqwest::Client::new(), &[], None, None);
        r.remember("v1", "aac", &stream(ResolveRoute::Innertube("ios".into())));
        r.report_refused("v1");
        let now = r.clock.now_s();
        assert!(r.refused_for("v1", "ios", now));
        assert!(!r.refused_for("v1", "android_vr", now));
        assert!(!r.refused_for("v2", "ios", now));
        // The URL is forgotten: the next resolve asks again.
        assert!(r.cached("v1", "aac").is_none());
        assert!(!r.refused_for("v1", "ios", now + REFUSED_FOR_S + 1));
    }
}
