//! Player orchestration (see `docs/specs/player-queue.md`): the queue, the audio
//! engine and the resolver. Rust owns the state; the UI mirrors it via events.

pub mod queue;

use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sonora_audio::{
    AudioEngine, EngineConfig, EngineEvent, PlayableItem, PlaybackState, SkipSegment, Source,
    SourceCache,
};
use sonora_cache::AudioCache;
use sonora_common::Track;
use sonora_common::cache::unix_now;
use sonora_library::Database;
use sonora_resolver::{AudioPrefs, Resolver};
use specta::Type;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio::sync::watch;

use self::queue::{PlayContext, Queue, QueueEntry, RepeatMode, Step};
use crate::state::DbState;

/// A play counts after this much listening (or half the track).
const COUNT_AS_PLAY_MS: u64 = 30_000;
/// Consecutive source failures on one track before skipping it.
const MAX_RETRIES: u32 = 5;
const PREFETCH: usize = 2;
const PERSIST_KEY: &str = "player";
const PERSIST_EVERY: Duration = Duration::from_secs(2);
/// Entries per list in a `QueueView` event.
const QUEUE_VIEW_LIMIT: usize = 100;

#[derive(Debug, Clone, Serialize, Type)]
pub struct PlayerStateView {
    pub current: Option<QueueEntry>,
    pub status: PlaybackState,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub shuffle: bool,
    /// Smart shuffle (recommendations blended into the list).
    pub smart_shuffle: bool,
    pub repeat: RepeatMode,
    pub volume: f32,
    pub muted: bool,
    pub has_next: bool,
    pub has_previous: bool,
    pub context: Option<PlayContext>,
    /// Last playback error, cleared when a track starts.
    pub error: Option<String>,
    pub sleep_timer: Option<SleepTimerView>,
}

/// Sleep timer: pauses at `ends_at_ms` (Unix ms) or when the current track ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub struct SleepTimerView {
    pub ends_at_ms: Option<i64>,
    pub end_of_track: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct QueueView {
    pub current: Option<QueueEntry>,
    pub context: Option<PlayContext>,
    /// "Next in queue" (user queue), up to 100.
    pub next_up: Vec<QueueEntry>,
    /// "Next from <context>", up to 100.
    pub next_from_context: Vec<QueueEntry>,
    pub total_next_up: u32,
    pub total_from_context: u32,
}

/// Output levels (RMS, 0–1) per channel, sent at 30 Hz to subscribers.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
pub struct Levels {
    pub l: f32,
    pub r: f32,
}

/// Interval between level updates (30 Hz).
const LEVELS_EVERY: Duration = Duration::from_millis(33);

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct PositionUpdate {
    pub pos_ms: u64,
    pub dur_ms: u64,
}

/// Emitted on every player state change (Rust → UI only).
#[derive(Debug, Clone, Serialize, Type, tauri_specta::Event)]
pub struct PlayerStateChanged(pub PlayerStateView);

/// Emitted when the queue changes (Rust → UI only).
#[derive(Debug, Clone, Serialize, Type, tauri_specta::Event)]
pub struct QueueChanged(pub QueueView);

/// A non-music part of a video was skipped (only when the user wants to know).
#[derive(Debug, Clone, Serialize, Type, tauri_specta::Event)]
pub struct SegmentSkipped {
    pub track_id: String,
    pub category: String,
    pub from_ms: u64,
    pub to_ms: u64,
}

/// SponsorBlock answers are cached this long.
const SEGMENTS_TTL: i64 = 7 * 24 * 3600;

/// Lets the engine read cached heads and store completed streams.
struct EngineCache(Arc<AudioCache>);

impl SourceCache for EngineCache {
    fn head(&self, id: &str, ext: &str, total: Option<u64>) -> Option<Vec<u8>> {
        self.0.head_as(id, ext, total)
    }

    fn store_complete(&self, id: &str, ext: &str, bytes: Vec<u8>) {
        if let Err(e) = self.0.store_complete(id, ext, &bytes) {
            tracing::debug!(id, "cannot cache completed stream: {e}");
        }
    }
}

/// What is persisted and restored across restarts.
#[derive(Serialize, Deserialize)]
struct Snapshot {
    queue: Queue,
    position_ms: u64,
    volume: f32,
    muted: bool,
}

struct Inner {
    queue: Queue,
    status: PlaybackState,
    position_ms: u64,
    duration_ms: u64,
    volume: f32,
    muted: bool,
    /// The engine has the current entry loaded (false after a restore).
    loaded: bool,
    /// Bumped on every load so stale async resolutions are dropped.
    token: u64,
    retries: u32,
    listened_ms: u64,
    last_pos_ms: u64,
    error: Option<String>,
    dirty: bool,
    /// Entry handed to the engine as the next deck (gapless/crossfade).
    preloaded: Option<QueueEntry>,
    sleep: Option<SleepTimerView>,
    /// Bumped when the timer changes, so an old countdown task does nothing.
    sleep_gen: u64,
}

pub struct Player {
    inner: Mutex<Inner>,
    engine: AudioEngine,
    resolver: Option<Arc<Resolver>>,
    cache: Option<Arc<AudioCache>>,
    db: watch::Receiver<DbState>,
    app: AppHandle,
    /// Position streams (main window, mini player); closed ones are dropped.
    position_channels: Mutex<Vec<Channel<PositionUpdate>>>,
    /// Level subscribers; the sender thread runs only while there are some.
    level_channels: Mutex<Vec<Channel<Levels>>>,
    /// Id pinned in the audio cache (the current track).
    pinned: Mutex<Option<String>>,
    /// (track id, id whose stream plays): differ when a video plays as its
    /// audio version. A refused stream is reported for the latter.
    streaming: Mutex<Option<(String, String)>>,
    /// In-process observers of state changes (OS media session).
    observers: Mutex<Vec<StateObserver>>,
    /// Loudness (LUFS) learned from resolved streams, for cached replays of
    /// tracks that aren't in the library yet.
    loudness_memo: Mutex<std::collections::HashMap<String, f64>>,
    /// Songs whose video was taken down or can't play, and another upload
    /// of the same song that plays instead (track id → stream id).
    alternatives: Mutex<std::collections::HashMap<String, String>>,
    /// Seeks so far: a Jam tells the listener's own seeks from its corrections.
    seeks: AtomicU64,
    /// Songs started since Sonora opened (by id and by title and artist):
    /// shuffle's recommendations and autoplay don't bring them back.
    heard: Mutex<std::collections::HashSet<String>>,
}

type StateObserver = Box<dyn Fn(&PlayerStateView) + Send + Sync>;

fn lock(m: &Mutex<Inner>) -> std::sync::MutexGuard<'_, Inner> {
    // A panic while holding the lock leaves plain data behind: keep going.
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Player {
    pub fn new(
        app: AppHandle,
        resolver: Option<Arc<Resolver>>,
        cache: Option<Arc<AudioCache>>,
        db: watch::Receiver<DbState>,
    ) -> Result<Arc<Self>, sonora_audio::AudioError> {
        let (engine, events) = AudioEngine::new(EngineConfig {
            cache: cache
                .clone()
                .map(|c| Arc::new(EngineCache(c)) as Arc<dyn SourceCache>),
            ..EngineConfig::default()
        })?;
        let player = Arc::new(Self {
            inner: Mutex::new(Inner {
                queue: Queue::default(),
                status: PlaybackState::Stopped,
                position_ms: 0,
                duration_ms: 0,
                volume: 0.8,
                muted: false,
                loaded: false,
                token: 0,
                retries: 0,
                listened_ms: 0,
                last_pos_ms: 0,
                error: None,
                dirty: false,
                preloaded: None,
                sleep: None,
                sleep_gen: 0,
            }),
            engine,
            resolver,
            cache,
            db,
            app,
            position_channels: Mutex::new(Vec::new()),
            level_channels: Mutex::new(Vec::new()),
            pinned: Mutex::new(None),
            streaming: Mutex::new(None),
            alternatives: Mutex::default(),
            seeks: AtomicU64::new(0),
            heard: Mutex::default(),
            observers: Mutex::default(),
            loudness_memo: Mutex::default(),
        });
        player.engine.set_volume(0.8);
        let weak = Arc::downgrade(&player);
        std::thread::Builder::new()
            .name("sonora-player-events".into())
            .spawn(move || {
                for ev in events {
                    let Some(p) = weak.upgrade() else { break };
                    p.on_engine_event(ev);
                }
            })
            .map_err(|e| sonora_audio::AudioError::Output(e.to_string()))?;
        Ok(player)
    }

    fn database(&self) -> Option<Arc<Database>> {
        match &*self.db.borrow() {
            DbState::Ready(db) => Some(db.clone()),
            _ => None,
        }
    }

    // ---------------------------------------------------------------- views & events

    fn state_view(inner: &Inner) -> PlayerStateView {
        PlayerStateView {
            current: inner.queue.current().cloned(),
            status: inner.status,
            position_ms: inner.position_ms,
            duration_ms: inner.duration_ms,
            shuffle: inner.queue.shuffle,
            smart_shuffle: inner.queue.smart,
            repeat: inner.queue.repeat,
            volume: inner.volume,
            muted: inner.muted,
            has_next: inner.queue.has_next(),
            has_previous: inner.queue.has_previous(),
            context: inner.queue.context.clone(),
            error: inner.error.clone(),
            sleep_timer: inner.sleep,
        }
    }

    fn queue_view(inner: &Inner, offset: usize, limit: usize) -> QueueView {
        // Page over "user queue ++ upcoming context", then split at the boundary.
        let user = inner.queue.user_queue();
        let context: Vec<&QueueEntry> = inner.queue.upcoming_context().collect();
        let end = offset.saturating_add(limit);
        let user_page = user
            .get(offset.min(user.len())..end.min(user.len()))
            .unwrap_or(&[]);
        let ctx_from = offset.saturating_sub(user.len()).min(context.len());
        let ctx_to = end.saturating_sub(user.len()).min(context.len());
        QueueView {
            current: inner.queue.current().cloned(),
            context: inner.queue.context.clone(),
            next_up: user_page.to_vec(),
            next_from_context: context[ctx_from..ctx_to]
                .iter()
                .map(|e| (*e).clone())
                .collect(),
            total_next_up: user.len() as u32,
            total_from_context: context.len() as u32,
        }
    }

    pub fn state(&self) -> PlayerStateView {
        Self::state_view(&lock(&self.inner))
    }

    pub fn queue_page(&self, offset: usize, limit: usize) -> QueueView {
        Self::queue_view(&lock(&self.inner), offset, limit.min(500))
    }

    /// Calls `f` with every new state (from the thread that changed it: keep it quick).
    pub fn observe(&self, f: impl Fn(&PlayerStateView) + Send + Sync + 'static) {
        self.observers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(Box::new(f));
    }

    pub(crate) fn emit_state(&self) {
        let view = self.state();
        for f in self
            .observers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
        {
            f(&view);
        }
        if let Err(e) = PlayerStateChanged(view).emit(&self.app) {
            tracing::debug!("cannot emit player state: {e}");
        }
    }

    fn emit_queue(&self) {
        self.check_preloaded();
        let view = self.queue_page(0, QUEUE_VIEW_LIMIT);
        if let Err(e) = QueueChanged(view).emit(&self.app) {
            tracing::debug!("cannot emit queue: {e}");
        }
    }

    pub fn subscribe_position(&self, channel: Channel<PositionUpdate>) {
        if let Ok(mut c) = self.position_channels.lock() {
            c.push(channel);
        }
    }

    /// Streams levels at 30 Hz to `channel` until unsubscribed (or the window goes away).
    pub fn subscribe_levels(self: &Arc<Self>, channel: Channel<Levels>) {
        let start = {
            let mut c = self
                .level_channels
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            c.push(channel);
            c.len() == 1
        };
        if !start {
            return;
        }
        self.engine.set_levels(true);
        let this = Arc::downgrade(self);
        let spawned = std::thread::Builder::new()
            .name("sonora-levels".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(LEVELS_EVERY);
                    let Some(player) = this.upgrade() else { break };
                    let (l, r) = player.engine.take_levels();
                    let mut c = player
                        .level_channels
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    c.retain(|ch| ch.send(Levels { l, r }).is_ok());
                    if c.is_empty() {
                        player.engine.set_levels(false);
                        break;
                    }
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("cannot start the levels thread: {e}");
            self.engine.set_levels(false);
        }
    }

    /// Stops every level stream (the thread notices and exits).
    pub fn unsubscribe_levels(&self) {
        self.level_channels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }

    // ---------------------------------------------------------------- engine events

    fn on_engine_event(self: &Arc<Self>, ev: EngineEvent) {
        match ev {
            EngineEvent::StateChanged(s) => {
                lock(&self.inner).status = s;
                self.emit_state();
            }
            EngineEvent::Position { pos_ms, dur_ms } => {
                {
                    let mut i = lock(&self.inner);
                    let delta = pos_ms.saturating_sub(i.last_pos_ms);
                    if i.status == PlaybackState::Playing && delta > 0 && delta < 2_000 {
                        i.listened_ms += delta;
                    }
                    i.last_pos_ms = pos_ms;
                    i.position_ms = pos_ms;
                    if dur_ms > 0 {
                        i.duration_ms = dur_ms;
                    }
                    i.dirty = true;
                }
                if let Ok(mut channels) = self.position_channels.lock() {
                    // A reloaded or closed window's channel fails: forget it.
                    channels.retain(|ch| ch.send(PositionUpdate { pos_ms, dur_ms }).is_ok());
                }
            }
            EngineEvent::TrackStarted(id) => {
                let mut i = lock(&self.inner);
                i.loaded = true;
                i.error = None;
                let track = i
                    .queue
                    .current()
                    .map(|e| e.track.clone())
                    .filter(|t| t.video_id == id);
                drop(i);
                self.emit_state();
                if let (Some(t), Some(s), false) = (track, self.scrobbler(), self.private_session())
                {
                    s.now_playing(&t);
                }
            }
            EngineEvent::TrackEnded(_) => {
                lock(&self.inner).preloaded = None;
                self.finish_current(false);
                let stop_here = self.take_end_of_track_timer();
                let step = lock(&self.inner).queue.next(true);
                match step {
                    // Sleep timer: the next track is ready, but paused.
                    Step::Play(entry) if stop_here => self.start(entry, 0, false),
                    // Queue exhausted: autoplay a radio seeded by the last track.
                    Step::Stop if !stop_here && self.autoplay_enabled() => {
                        let this = self.clone();
                        let token = lock(&self.inner).token;
                        tauri::async_runtime::spawn(async move {
                            let step = if this.extend_with_radio(token).await {
                                lock(&this.inner).queue.next(true)
                            } else {
                                Step::Stop
                            };
                            this.apply(step);
                        });
                    }
                    step => self.apply(step),
                }
            }
            EngineEvent::NearEnd(id) => self.preload_next(&id),
            EngineEvent::Transition { to, .. } => self.on_transition(&to),
            EngineEvent::SegmentSkipped {
                track_id,
                category,
                from_ms,
                to_ms,
            } => {
                let notify = self
                    .app
                    .state::<crate::state::AppState>()
                    .settings
                    .lock()
                    .is_ok_and(|s| s.segments.notify_on_skip);
                if notify {
                    let ev = SegmentSkipped {
                        track_id,
                        category,
                        from_ms,
                        to_ms,
                    };
                    if let Err(e) = ev.emit(&self.app) {
                        tracing::debug!("cannot emit segment skipped: {e}");
                    }
                }
            }
            EngineEvent::Error {
                message,
                recoverable,
                ..
            } => self.on_error(message, recoverable),
        }
    }

    fn on_error(self: &Arc<Self>, message: String, recoverable: bool) {
        // An empty answer or a network hiccup is worth another try too.
        let recoverable = recoverable || is_transient(&message);
        let (retry, entry, pos, attempt) = {
            let mut i = lock(&self.inner);
            i.error = Some(message.clone());
            i.retries += 1;
            (
                recoverable && i.retries <= MAX_RETRIES,
                i.queue.current().cloned(),
                i.position_ms,
                i.retries,
            )
        };
        tracing::warn!(retry, "playback error: {message}");
        match entry {
            // Taken down or not playable: another upload of the same song.
            Some(e) if !retry && is_unavailable(&message) => {
                let me = self.clone();
                tauri::async_runtime::spawn(async move {
                    let tried = me
                        .alternatives
                        .lock()
                        .is_ok_and(|a| a.contains_key(&e.track.video_id));
                    let alt = if tried {
                        None
                    } else {
                        me.alternative_of(&e.track).await
                    };
                    let still =
                        lock(&me.inner).queue.current().map(|c| c.entry_id) == Some(e.entry_id);
                    if !still {
                        return;
                    }
                    match alt {
                        Some(id) => {
                            tracing::info!(
                                track = e.track.video_id,
                                upload = id,
                                "playing another upload"
                            );
                            if let Ok(mut a) = me.alternatives.lock() {
                                a.insert(e.track.video_id.clone(), id);
                            }
                            lock(&me.inner).retries = 0;
                            me.start(e, 0, true);
                        }
                        None => {
                            lock(&me.inner).retries = 0;
                            let step = lock(&me.inner).queue.next(false);
                            me.apply(step);
                        }
                    }
                });
            }
            Some(e) if retry => {
                // Expired URL or network hiccup: fetch a fresh URL, continue where we were.
                if let Some(r) = &self.resolver {
                    let stream_id = self
                        .streaming
                        .lock()
                        .ok()
                        .and_then(|s| s.clone())
                        .filter(|(track, _)| *track == e.track.video_id)
                        .map_or_else(|| e.track.video_id.clone(), |(_, id)| id);
                    if is_refused(&message) || is_empty_answer(&message) {
                        // googlevideo cut this URL mid-song: another client's
                        // URL plays to the end (instead of pause/resume loops).
                        r.report_refused(&stream_id);
                    } else {
                        r.invalidate(&stream_id);
                    }
                    r.invalidate(&e.track.video_id);
                }
                // A short, growing pause: retrying at once used up every
                // client within a second when googlevideo refused them.
                let me = self.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(250 * u64::from(attempt))).await;
                    let still =
                        lock(&me.inner).queue.current().map(|c| c.entry_id) == Some(e.entry_id);
                    if still {
                        me.start(e, pos, true);
                    }
                });
            }
            Some(_) => {
                // Give up on this track and move on.
                lock(&self.inner).retries = 0;
                let step = lock(&self.inner).queue.next(false);
                self.apply(step);
            }
            None => self.emit_state(),
        }
    }

    // ---------------------------------------------------------------- playback

    /// Loads `entry` (local file if downloaded, otherwise a resolved stream).
    /// The keys a song is known by this session: its id, and its title and
    /// main artist (another upload of the same song is the same song).
    fn song_keys(t: &Track) -> [String; 2] {
        let artist = t.artists.first().map_or("", |a| a.name.as_str());
        [
            format!("id:{}", t.video_id),
            crate::dj::song_key(&t.title, artist),
        ]
    }

    fn remember_heard(&self, t: &Track) {
        if let Ok(mut h) = self.heard.lock() {
            if h.len() > 5000 {
                h.clear();
            }
            h.extend(Self::song_keys(t));
        }
    }

    /// Whether this song (or another upload of it) already played this session.
    pub fn heard_before(&self, t: &Track) -> bool {
        self.heard
            .lock()
            .is_ok_and(|h| Self::song_keys(t).iter().any(|k| h.contains(k)))
    }

    fn start(self: &Arc<Self>, entry: QueueEntry, start_ms: u64, autoplay: bool) {
        self.pin(&entry.track.video_id);
        self.remember_heard(&entry.track);
        let token = {
            let mut i = lock(&self.inner);
            i.token += 1;
            i.preloaded = None;
            i.status = PlaybackState::Loading;
            i.position_ms = start_ms;
            i.last_pos_ms = start_ms;
            i.duration_ms = entry.track.duration_ms.unwrap_or(0);
            i.loaded = false;
            i.dirty = true;
            i.token
        };
        self.emit_state();
        self.emit_queue();
        self.send_skips(entry.track.clone());
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            let item = match this.playable(&entry.track).await {
                Ok(item) => item,
                Err(msg) => {
                    if lock(&this.inner).token == token {
                        this.on_error(msg, false);
                    }
                    return;
                }
            };
            if lock(&this.inner).token != token {
                return; // the user moved on while we were resolving
            }
            this.engine
                .load(item, Duration::from_millis(start_ms), autoplay);
            this.prefetch_next();
        });
    }

    /// Normalization gain (dB) for `id` from the playback settings: per-track
    /// or album loudness from the library, else what the stream told us.
    fn gain_for(&self, id: &str, stream_lufs: Option<f64>) -> f32 {
        use sonora_common::settings::Normalization;
        let (mode, target) = self
            .app
            .state::<crate::state::AppState>()
            .settings
            .lock()
            .map_or((Normalization::Off, -14.0), |s| {
                (
                    s.playback.normalization,
                    f64::from(s.playback.normalization_target),
                )
            });
        if mode == Normalization::Off {
            return 0.0;
        }
        let (track_lufs, album_lufs) = self
            .database()
            .and_then(|db| {
                let id = id.to_owned();
                db.read(move |c| sonora_library::tracks::loudness(c, &id))
                    .ok()
            })
            .unwrap_or((None, None));
        let memo = self
            .loudness_memo
            .lock()
            .ok()
            .and_then(|m| m.get(id).copied());
        let own = track_lufs.or(stream_lufs).or(memo);
        let lufs = match mode {
            Normalization::Album => album_lufs.or(own),
            _ => own,
        };
        lufs.map_or(0.0, |l| sonora_audio::loudness::gain_db(target, l) as f32)
    }

    /// Remembers a stream's loudness (memory now, library when the track is in it).
    fn learn_loudness(&self, id: &str, lufs: f64) {
        if let Ok(mut m) = self.loudness_memo.lock() {
            if m.len() > 2_000 {
                m.clear();
            }
            m.insert(id.to_owned(), lufs);
        }
        if let Some(db) = self.database() {
            let id = id.to_owned();
            db.write_detached(move |c| sonora_library::tracks::set_loudness(c, &id, lufs));
        }
    }

    async fn playable(&self, track: &Track) -> Result<PlayableItem, String> {
        let local = self.database().and_then(|db| {
            let id = track.video_id.clone();
            db.read(move |c| sonora_library::tracks::local_file(c, &id))
                .ok()
                .flatten()
        });
        let duration_hint = track.duration_ms.map(Duration::from_millis);
        if let Some(path) = local.filter(|p| std::path::Path::new(p).is_file()) {
            return Ok(PlayableItem {
                id: track.video_id.clone(),
                source: Source::File(path.into()),
                gain_db: self.gain_for(&track.video_id, None),
                duration_hint,
            });
        }
        if let Some(path) = self
            .cache
            .as_ref()
            // Either container: both decode far faster than real time now.
            .and_then(|c| c.complete_path(&track.video_id))
        {
            return Ok(PlayableItem {
                id: track.video_id.clone(),
                source: Source::File(path),
                gain_db: self.gain_for(&track.video_id, None),
                duration_hint,
            });
        }
        if self.offline() {
            return Err("offline mode: this track is not downloaded".into());
        }
        let resolver = self
            .resolver
            .as_ref()
            .ok_or("stream resolver unavailable")?;
        // Another upload when this one was taken down; a music video can
        // play as its audio version (the entry keeps its id either way).
        let alternative = self
            .alternatives
            .lock()
            .ok()
            .and_then(|a| a.get(&track.video_id).cloned());
        let stream_id = match alternative {
            Some(id) => id,
            None => self
                .audio_version_of(track)
                .await
                .unwrap_or_else(|| track.video_id.clone()),
        };
        if let Ok(mut st) = self.streaming.lock() {
            *st = Some((track.video_id.clone(), stream_id.clone()));
        }
        let s = resolver
            .resolve(&stream_id, &self.prefs())
            .await
            .map_err(|e| e.to_string())?;
        let stream_lufs = s
            .loudness_db
            .map(|db| sonora_audio::loudness::lufs_from_youtube(f64::from(db)));
        if let Some(lufs) = stream_lufs {
            self.learn_loudness(&track.video_id, lufs);
        }
        Ok(PlayableItem {
            id: track.video_id.clone(),
            source: Source::Http {
                url: s.url,
                headers: s.headers,
                content_length: s.content_length,
                mime: Some(s.mime),
            },
            gain_db: self.gain_for(&track.video_id, stream_lufs),
            duration_hint: s.duration_ms.map(Duration::from_millis).or(duration_hint),
        })
    }

    fn pin(&self, id: &str) {
        let Some(cache) = &self.cache else { return };
        if let Ok(mut p) = self.pinned.lock() {
            if let Some(old) = p.take() {
                cache.unpin(&old);
            }
            cache.pin(id);
            *p = Some(id.to_owned());
        }
    }

    /// Resolves the next tracks and caches their first seconds, so pressing
    /// "next" starts without waiting for the network.
    /// Stream preferences from the playback settings.
    ///
    /// Opus (itag 251) when the user picked high quality, else AAC. Opus
    /// goes through libopus: the old pure-Rust decoder ran at 1.5x real
    /// time on the user's PC and starved the output (T3.16, T5.2).
    fn prefs(&self) -> AudioPrefs {
        use sonora_common::settings::{StreamFormat, StreamingQuality};
        let (saver, opus) = self
            .app
            .state::<crate::state::AppState>()
            .settings
            .lock()
            .map(|s| {
                (
                    s.playback.quality == StreamingQuality::Saver,
                    s.playback.stream_format == StreamFormat::Opus,
                )
            })
            .unwrap_or((false, false));
        AudioPrefs {
            prefer_opus: opus && !saver,
            low_bitrate: saver,
        }
    }

    /// Switches the output device (`None` = system default) without stopping.
    pub fn set_output_device(&self, id: Option<String>) {
        self.engine.set_output_device(id);
    }

    /// Headphones connected or removed: the sound follows the new route
    /// (called by the Android media service; the PC follows by itself).
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn reopen_output(&self) {
        self.engine.reopen_output();
    }

    /// EQ and speed from settings (applied live).
    pub fn apply_audio_settings(&self, settings: &sonora_common::settings::Settings) {
        let eq = &settings.equalizer;
        self.engine.set_eq(eq.enabled, eq.band_array(), eq.preamp);
        self.engine.set_speed(settings.playback.speed);
    }

    /// Sleep timer: pause after `minutes`, or at the end of the current track;
    /// both `None`/false cancel it.
    pub fn set_sleep_timer(self: &Arc<Self>, minutes: Option<u32>, end_of_track: bool) {
        let generation = {
            let mut i = lock(&self.inner);
            i.sleep_gen += 1;
            i.sleep = if end_of_track {
                Some(SleepTimerView {
                    ends_at_ms: None,
                    end_of_track: true,
                })
            } else {
                minutes.map(|m| SleepTimerView {
                    ends_at_ms: Some(
                        sonora_common::cache::unix_now() * 1000 + i64::from(m) * 60_000,
                    ),
                    end_of_track: false,
                })
            };
            i.sleep_gen
        };
        if end_of_track {
            // Don't glide into the next track: it must stop where this one ends.
            lock(&self.inner).preloaded = None;
            self.engine.clear_next();
        }
        if let Some(m) = minutes.filter(|_| !end_of_track) {
            let this = self.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(u64::from(m) * 60)).await;
                let fire = {
                    let mut i = lock(&this.inner);
                    let fire = i.sleep_gen == generation && i.sleep.is_some();
                    if fire {
                        i.sleep = None;
                    }
                    fire
                };
                if fire {
                    tracing::info!("sleep timer: pausing");
                    this.pause();
                    this.emit_state();
                }
            });
        }
        self.emit_state();
    }

    /// True (and clears the timer) when the "end of track" timer should stop here.
    fn take_end_of_track_timer(&self) -> bool {
        let mut i = lock(&self.inner);
        if i.sleep.is_some_and(|s| s.end_of_track) {
            i.sleep = None;
            i.sleep_gen += 1;
            true
        } else {
            false
        }
    }

    /// Offline mode: never touch the network (downloads and cache only).
    fn offline(&self) -> bool {
        self.app
            .state::<crate::state::AppState>()
            .settings
            .lock()
            .is_ok_and(|s| s.storage.offline_mode)
    }

    fn prefetch_next(&self) {
        if self.offline() {
            return;
        }
        let Some(resolver) = self.resolver.clone() else {
            return;
        };
        let cache = self.cache.clone();
        let ids: Vec<String> = lock(&self.inner)
            .queue
            .peek_next(PREFETCH)
            .iter()
            .map(|e| e.track.video_id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        let prefs = self.prefs();
        tauri::async_runtime::spawn(async move {
            resolver.prefetch(&ids, prefs).await;
            let Some(cache) = cache else { return };
            let Ok(http) = sonora_common::http::shared() else {
                return;
            };
            for id in ids {
                // A head in the preferred container is enough.
                let want = if prefs.prefer_opus { "webm" } else { "m4a" };
                if cache.ext_of(&id).as_deref() == Some(want) {
                    continue;
                }
                let Ok(s) = resolver.resolve(&id, &prefs).await else {
                    continue;
                };
                if let Err(e) = prefetch_head(http, &cache, &id, &s).await {
                    tracing::debug!(id, "head prefetch failed: {e}");
                }
            }
        });
    }

    /// Fetches the SponsorBlock segments of `track` and hands them to the engine.
    fn send_skips(self: &Arc<Self>, track: Track) {
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            if let Some(skips) = this.skip_segments(&track).await {
                this.engine.set_skips(track.video_id, skips);
            }
        });
    }

    /// Non-music parts of a music video (docs/specs/integrations.md). Only for
    /// videos that play as themselves (not replaced by their audio version).
    async fn skip_segments(&self, track: &Track) -> Option<Vec<SkipSegment>> {
        use sonora_common::TrackKind;
        use sonora_common::cache::KvCache;
        use sonora_integrations::sponsorblock::{self, Segment};
        if track.kind != TrackKind::Video {
            return None;
        }
        let seg = self
            .app
            .state::<crate::state::AppState>()
            .settings
            .lock()
            .ok()
            .map(|s| s.segments.clone())?;
        if !seg.sponsorblock || seg.categories.is_empty() || self.offline() {
            return None;
        }
        if self.audio_version_of(track).await.is_some() {
            return None;
        }
        let key = format!("sponsorblock:{}", track.video_id);
        let cache = self
            .database()
            .map(sonora_library::api_cache::ApiCache::new);
        let cached = cache
            .as_ref()
            .and_then(|c| c.get(&key))
            .and_then(|e| serde_json::from_slice::<Vec<Segment>>(&e.value).ok());
        let segments = match cached {
            Some(s) => s,
            None => {
                let http = sonora_common::http::shared().ok()?;
                let s = sponsorblock::fetch(http, &track.video_id, &seg.categories)
                    .await
                    .inspect_err(|e| tracing::debug!(id = track.video_id, "{e}"))
                    .ok()?;
                if let (Some(c), Ok(bytes)) = (&cache, serde_json::to_vec(&s)) {
                    c.put(&key, bytes, SEGMENTS_TTL);
                }
                s
            }
        };
        let skips: Vec<SkipSegment> = segments
            .into_iter()
            .filter(|s| seg.categories.contains(&s.category))
            .map(|s| SkipSegment {
                start: Duration::from_millis(s.start_ms),
                end: Duration::from_millis(s.end_ms),
                category: s.category,
            })
            .collect();
        (!skips.is_empty()).then_some(skips)
    }

    /// Private session on (Settings or the player's menu).
    pub fn private_session(&self) -> bool {
        self.app
            .state::<crate::state::AppState>()
            .settings
            .lock()
            .is_ok_and(|s| s.playback.private_session)
    }

    fn autoplay_enabled(&self) -> bool {
        self.app
            .state::<crate::state::AppState>()
            .settings
            .lock()
            .is_ok_and(|s| s.playback.autoplay_radio)
    }

    /// Autoplay (docs/specs/player-queue.md, T5.7): radios of the current
    /// song and the last ones the listener let play, blended (songs more
    /// radios agree on first), without what played in the last 3 hours or
    /// artists skipped 3+ times lately, with one of the listener's own songs
    /// every fifth. Returns true if the queue now continues.
    async fn extend_with_radio(&self, token: u64) -> bool {
        use sonora_library::mixes;
        let Some(seed) = lock(&self.inner).queue.current().map(|e| e.track.clone()) else {
            return false;
        };
        let Some(ytm) = self.app.state::<crate::state::AppState>().ytm.clone() else {
            return false;
        };
        let since = sonora_common::cache::unix_now() - 3 * 3600;
        let db = self.database();
        let plays: Vec<mixes::PlayRow> = db
            .as_ref()
            .and_then(|db| db.read(move |c| mixes::plays_since(c, since)).ok())
            .unwrap_or_default();
        let mut exclude: std::collections::HashSet<String> =
            plays.iter().map(|p| p.track_id.clone()).collect();
        exclude.insert(seed.video_id.clone());
        let mut skips: std::collections::HashMap<&str, u32> = std::collections::HashMap::new();
        for p in plays.iter().filter(|p| p.skipped) {
            *skips.entry(p.artist.as_str()).or_default() += 1;
        }
        let banned: std::collections::HashSet<String> = skips
            .into_iter()
            .filter(|(_, n)| *n >= 3)
            .map(|(a, _)| a.to_owned())
            .collect();
        // Seeds: the current song, then the last two listened to the end.
        let mut seeds = vec![seed.video_id.clone()];
        for p in plays.iter().rev().filter(|p| !p.skipped) {
            if seeds.len() >= 3 {
                break;
            }
            if !seeds.contains(&p.track_id) {
                seeds.push(p.track_id.clone());
            }
        }
        let mut radios = Vec::new();
        for id in &seeds {
            let watch = sonora_common::WatchSeed {
                video_id: Some(id.clone()),
                playlist_id: None,
                params: None,
            };
            match ytm.get_watch_playlist(&watch, true, None).await {
                Ok(r) => radios.push(r.tracks),
                Err(e) => tracing::debug!("autoplay radio failed: {e}"),
            }
        }
        if radios.is_empty() {
            return false;
        }
        // The listener's own songs by the artists these radios lead with.
        let artists: Vec<String> = radios
            .iter()
            .flat_map(|r| r.iter().take(8))
            .filter_map(|t| t.artists.first().and_then(|a| a.id.clone()))
            .collect();
        let familiar = db
            .as_ref()
            .and_then(|db| {
                db.read(move |c| sonora_library::taste::known_tracks_by(c, &artists, 15))
                    .ok()
            })
            .unwrap_or_default();
        let tracks = mixes::autoplay_queue(radios, familiar, &exclude, &banned, 5, 25);
        // Nothing the listener hid ("Hide song", "Don't play this artist").
        let tracks = match db
            .as_ref()
            .and_then(|db| db.read(sonora_library::hidden::get).ok())
        {
            Some(h) => h.filter(tracks),
            None => tracks,
        };
        // Only what fits the listener (no far-off languages or genres).
        let tracks = match db.as_ref().and_then(|db| {
            let now = sonora_common::cache::unix_now();
            db.read(move |c| sonora_library::fit::TasteFit::load(c, now))
                .ok()
        }) {
            Some(fit) => fit.keep(tracks, 5),
            None => tracks,
        };
        // Nothing that already played this session (another upload of it
        // either), unless that leaves nothing to play.
        let fresh: Vec<Track> = tracks
            .iter()
            .filter(|t| !self.heard_before(t))
            .cloned()
            .collect();
        let tracks = if fresh.len() >= 5 { fresh } else { tracks };
        let mut i = lock(&self.inner);
        if i.token != token || i.queue.peek_auto_next().is_some() {
            return i.queue.peek_auto_next().is_some();
        }
        if tracks.is_empty() {
            return false;
        }
        let name = format!("Radio · {}", seed.title);
        i.queue.continue_with_radio(name, tracks);
        i.dirty = true;
        drop(i);
        self.emit_queue();
        self.emit_state();
        true
    }

    /// "Prefer audio versions": the song (ATV) matching a music video, found by
    /// searching and scoring with the matcher (≥ 0.9). Decisions are cached.
    async fn audio_version_of(&self, track: &Track) -> Option<String> {
        use sonora_common::TrackKind;
        use sonora_sync::matcher::{AUTO_MATCH, best_match, normalize_title, strip_artist_prefix};
        if track.kind != TrackKind::Video {
            return None;
        }
        let enabled = self
            .app
            .state::<crate::state::AppState>()
            .settings
            .lock()
            .is_ok_and(|s| s.playback.prefer_audio_versions);
        if !enabled || self.offline() {
            return None;
        }
        let key = format!("audio_version:{}", track.video_id);
        let cache = self
            .database()
            .map(sonora_library::api_cache::ApiCache::new);
        if let Some(entry) = cache.as_ref().and_then(|c| {
            use sonora_common::cache::KvCache;
            c.get(&key)
        }) && let Ok(found) = serde_json::from_slice::<Option<String>>(&entry.value)
        {
            return found;
        }
        let ytm = self.app.state::<crate::state::AppState>().ytm.clone()?;
        let artists: Vec<String> = track.artists.iter().map(|a| a.name.clone()).collect();
        let clean = Track {
            title: strip_artist_prefix(&track.title, &artists).to_owned(),
            ..track.clone()
        };
        let query = format!(
            "{} {}",
            artists.first().map_or("", String::as_str),
            normalize_title(&clean.title).title
        );
        let page = ytm
            .search(&query, Some(sonora_ytm::SearchFilter::Songs), None)
            .await
            .ok()?;
        let candidates: Vec<Track> = page
            .items
            .into_iter()
            .filter_map(|i| match i {
                sonora_common::ShelfItem::Track(t) => Some(t),
                _ => None,
            })
            .collect();
        let found = best_match(&clean, &candidates, AUTO_MATCH).map(|(t, score)| {
            tracing::debug!(
                video = track.video_id,
                song = t.video_id,
                score,
                "audio version"
            );
            t.video_id.clone()
        });
        if let Some(c) = cache
            && let Ok(bytes) = serde_json::to_vec(&found)
        {
            use sonora_common::cache::KvCache;
            c.put(&key, bytes, 30 * 24 * 3600);
        }
        found
    }

    /// Another upload of the same song (a different video id), searched and
    /// scored with the matcher, for a video that was taken down.
    async fn alternative_of(&self, track: &Track) -> Option<String> {
        use sonora_sync::matcher::{AUTO_MATCH, best_match, normalize_title, strip_artist_prefix};
        if track.kind == sonora_common::TrackKind::Local || self.offline() {
            return None;
        }
        let ytm = self.app.state::<crate::state::AppState>().ytm.clone()?;
        let artists: Vec<String> = track.artists.iter().map(|a| a.name.clone()).collect();
        let clean = Track {
            title: strip_artist_prefix(&track.title, &artists).to_owned(),
            ..track.clone()
        };
        let query = format!(
            "{} {}",
            artists.first().map_or("", String::as_str),
            normalize_title(&clean.title).title
        );
        let mut candidates: Vec<Track> = Vec::new();
        for filter in [
            sonora_ytm::SearchFilter::Songs,
            sonora_ytm::SearchFilter::Videos,
        ] {
            if let Ok(page) = ytm.search(&query, Some(filter), None).await {
                candidates.extend(page.items.into_iter().filter_map(|i| match i {
                    sonora_common::ShelfItem::Track(t) if t.video_id != track.video_id => Some(t),
                    _ => None,
                }));
            }
        }
        best_match(&clean, &candidates, AUTO_MATCH).map(|(t, _)| t.video_id.clone())
    }

    /// Crossfade for the transition from the current entry to `next`: none
    /// inside an album played in order (live and continuous albums).
    fn crossfade_for(&self, next: &QueueEntry) -> Duration {
        let secs = self
            .app
            .state::<crate::state::AppState>()
            .settings
            .lock()
            .map_or(0, |s| s.playback.crossfade_secs.min(12));
        let i = lock(&self.inner);
        let same_album = matches!(i.queue.context, Some(PlayContext::Album { .. }))
            && !i.queue.shuffle
            && i.queue.current().is_some_and(|cur| {
                cur.track.album.as_ref().and_then(|a| a.id.as_ref())
                    == next.track.album.as_ref().and_then(|a| a.id.as_ref())
            });
        if same_album {
            Duration::ZERO
        } else {
            Duration::from_secs(u64::from(secs))
        }
    }

    /// `NearEnd`: hands the engine the entry that follows (gapless or crossfade).
    fn preload_next(self: &Arc<Self>, ending: &str) {
        let (next, token) = {
            let i = lock(&self.inner);
            let current = i.queue.current().map(|e| e.track.video_id.as_str());
            if current != Some(ending) || i.sleep.is_some_and(|s| s.end_of_track) {
                return;
            }
            (i.queue.peek_auto_next(), i.token)
        };
        let Some(next) = next else {
            // Nothing follows: bring in a radio now so it starts without a gap.
            if self.autoplay_enabled() {
                let this = self.clone();
                let ending = ending.to_owned();
                tauri::async_runtime::spawn(async move {
                    if this.extend_with_radio(token).await {
                        this.preload_next(&ending);
                    }
                });
            }
            return;
        };
        let fade = self.crossfade_for(&next);
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            let Ok(item) = this.playable(&next.track).await else {
                return; // it will be loaded normally when the current one ends
            };
            if let Some(skips) = this.skip_segments(&next.track).await {
                this.engine.set_skips(next.track.video_id.clone(), skips);
            }
            let mut i = lock(&this.inner);
            if i.token != token || i.queue.peek_auto_next().as_ref() != Some(&next) {
                return; // the user moved on or the queue changed meanwhile
            }
            i.preloaded = Some(next);
            drop(i);
            this.engine.preload_next(item, fade);
        });
    }

    /// The preloaded entry became audible: advance the queue without reloading.
    fn on_transition(self: &Arc<Self>, to: &str) {
        let expected = lock(&self.inner).preloaded.take();
        self.finish_current(false);
        let step = lock(&self.inner).queue.next(true);
        match step {
            Step::Play(entry)
                if expected.as_ref().is_some_and(|e| e.track.video_id == to)
                    && entry.track.video_id == to =>
            {
                self.pin(&entry.track.video_id);
                {
                    let mut i = lock(&self.inner);
                    i.token += 1;
                    i.loaded = true;
                    i.retries = 0;
                    i.listened_ms = 0;
                    i.last_pos_ms = 0;
                    i.position_ms = 0;
                    i.duration_ms = entry.track.duration_ms.unwrap_or(0);
                    i.error = None;
                    i.dirty = true;
                }
                self.emit_state();
                self.emit_queue();
                self.prefetch_next();
            }
            // The queue no longer agrees with what the engine played: follow the queue.
            other => self.apply(other),
        }
    }

    /// Drops the engine's next deck if the queue now leads somewhere else.
    fn check_preloaded(&self) {
        let mut i = lock(&self.inner);
        let Some(pre) = &i.preloaded else { return };
        if i.queue.peek_auto_next().as_ref() != Some(pre) {
            i.preloaded = None;
            drop(i);
            self.engine.clear_next();
        }
    }

    fn apply(self: &Arc<Self>, step: Step) {
        match step {
            Step::Play(entry) => {
                let mut i = lock(&self.inner);
                i.listened_ms = 0;
                i.retries = 0;
                drop(i);
                self.start(entry, 0, true);
            }
            Step::Restart => {
                let (loaded, entry) = {
                    let i = lock(&self.inner);
                    (i.loaded, i.queue.current().cloned())
                };
                if loaded {
                    self.engine.seek(Duration::ZERO);
                    self.engine.play();
                    let mut i = lock(&self.inner);
                    i.last_pos_ms = 0;
                } else if let Some(e) = entry {
                    self.start(e, 0, true);
                }
            }
            Step::Stop => {
                self.engine.stop();
                let mut i = lock(&self.inner);
                i.status = PlaybackState::Stopped;
                i.loaded = false;
                i.position_ms = 0;
                i.dirty = true;
                drop(i);
                self.emit_state();
                self.emit_queue();
            }
        }
    }

    /// Records the current entry in history if it was listened to enough, or as
    /// a skip when the user moved on early.
    fn scrobbler(&self) -> Option<Arc<crate::scrobble::Scrobbler>> {
        self.app
            .try_state::<Arc<crate::scrobble::Scrobbler>>()
            .map(|s| s.inner().clone())
    }

    fn finish_current(&self, manual: bool) {
        let (entry, listened, duration, context) = {
            let mut i = lock(&self.inner);
            let listened = std::mem::take(&mut i.listened_ms);
            (
                i.queue.current().cloned(),
                listened,
                i.duration_ms,
                i.queue.context.clone(),
            )
        };
        let Some(entry) = entry else { return };
        // A private session leaves no trace (history, stats, scrobbles).
        if self.private_session() {
            return;
        }
        if let Some(s) = self.scrobbler() {
            s.listened(&entry.track, listened, duration);
        }
        let counts = listened >= COUNT_AS_PLAY_MS || (duration > 0 && listened * 2 >= duration);
        let skipped = !counts && manual && listened > 0;
        if !counts && !skipped {
            return;
        }
        let Some(db) = self.database() else { return };
        let mut track = entry.track;
        if track.duration_ms.is_none() && duration > 0 {
            // The stream knew how long it was: history and lists show it.
            track.duration_ms = Some(duration);
        }
        let play = sonora_library::tracks::Play {
            track,
            played_ms: listened,
            skipped,
            context: context.and_then(|c| serde_json::to_string(&c).ok()),
            played_at: unix_now(),
        };
        db.write_detached(move |c| sonora_library::tracks::record_play(c, &play));
    }

    // ---------------------------------------------------------------- commands

    pub fn play(self: &Arc<Self>, context: PlayContext, tracks: Vec<Track>, start: usize) {
        self.finish_current(true);
        // Hidden and (when filtered) explicit songs are skipped, except the
        // one the listener chose to start.
        let (tracks, start) = match self
            .database()
            .and_then(|db| db.read(sonora_library::hidden::get).ok())
            .filter(|h| !h.is_empty())
        {
            Some(h) => {
                let mut kept = Vec::with_capacity(tracks.len());
                let mut new_start = 0;
                for (i, t) in tracks.into_iter().enumerate() {
                    if i == start {
                        new_start = kept.len();
                        kept.push(t);
                    } else if h.keeps(&t) {
                        kept.push(t);
                    }
                }
                (kept, new_start)
            }
            None => (tracks, start),
        };
        // In shuffle, a list with the same song twice (mixes, merged
        // playlists) plays it once.
        let (tracks, start) = if lock(&self.inner).queue.shuffle {
            dedupe_songs(tracks, start)
        } else {
            (tracks, start)
        };
        let step = lock(&self.inner).queue.play(context, tracks, start);
        self.apply(step);
        // A new list in smart shuffle gets its own recommendations.
        if lock(&self.inner).queue.smart {
            self.blend_recommendations();
        }
    }

    /// Like `play`, but starts the first track at `position_ms` (Connect transfer).
    pub fn play_at(
        self: &Arc<Self>,
        context: PlayContext,
        tracks: Vec<Track>,
        start: usize,
        position_ms: u64,
    ) {
        self.play_from(context, tracks, start, position_ms, true);
    }

    /// Like `play_at`; `autoplay` false loads it paused (joining a paused Jam).
    pub fn play_from(
        self: &Arc<Self>,
        context: PlayContext,
        tracks: Vec<Track>,
        start: usize,
        position_ms: u64,
        autoplay: bool,
    ) {
        self.finish_current(true);
        let step = lock(&self.inner).queue.play(context, tracks, start);
        match step {
            Step::Play(entry) => {
                let mut i = lock(&self.inner);
                i.listened_ms = 0;
                i.retries = 0;
                drop(i);
                self.start(entry, position_ms, autoplay);
            }
            other => self.apply(other),
        }
    }

    pub fn toggle(self: &Arc<Self>) {
        let status = lock(&self.inner).status;
        if status == PlaybackState::Playing {
            self.pause();
        } else {
            self.resume();
        }
    }

    pub fn pause(&self) {
        self.engine.pause();
    }

    pub fn resume(self: &Arc<Self>) {
        let (loaded, entry, pos) = {
            let i = lock(&self.inner);
            (i.loaded, i.queue.current().cloned(), i.position_ms)
        };
        match (loaded, entry) {
            (true, _) => self.engine.play(),
            // Restored from disk: load lazily, at the saved position.
            (false, Some(e)) => self.start(e, pos, true),
            (false, None) => {}
        }
    }

    pub fn next(self: &Arc<Self>) {
        self.finish_current(true);
        let step = lock(&self.inner).queue.next(false);
        self.apply(step);
    }

    pub fn previous(self: &Arc<Self>) {
        let pos = lock(&self.inner).position_ms;
        if pos <= queue::RESTART_THRESHOLD_MS {
            self.finish_current(true);
        }
        let step = lock(&self.inner).queue.previous(pos);
        self.apply(step);
    }

    /// How many seeks there have been (see `seeks`).
    pub fn seek_count(&self) -> u64 {
        self.seeks.load(AtomicOrdering::Acquire)
    }

    pub fn seek(&self, ms: u64) {
        self.seeks.fetch_add(1, AtomicOrdering::AcqRel);
        {
            let mut i = lock(&self.inner);
            i.position_ms = ms;
            i.last_pos_ms = ms;
            i.dirty = true;
        }
        self.engine.seek(Duration::from_millis(ms));
    }

    fn apply_volume(&self) {
        let (v, muted) = {
            let i = lock(&self.inner);
            (i.volume, i.muted)
        };
        self.engine.set_volume(if muted { 0.0 } else { v });
        self.emit_state();
    }

    pub fn set_volume(&self, v: f32) {
        {
            let mut i = lock(&self.inner);
            i.volume = v.clamp(0.0, 1.0);
            i.muted = false;
            i.dirty = true;
        }
        self.apply_volume();
    }

    pub fn set_muted(&self, muted: bool) {
        {
            let mut i = lock(&self.inner);
            i.muted = muted;
            i.dirty = true;
        }
        self.apply_volume();
    }

    pub fn set_shuffle(&self, on: bool) {
        {
            let mut i = lock(&self.inner);
            i.queue.set_shuffle(on);
            i.dirty = true;
        }
        self.emit_state();
        self.emit_queue();
        self.prefetch_next();
    }

    /// Smart shuffle, like Spotify's: shuffle plus songs recommended from the
    /// list (one every four), marked in the queue; off takes them out.
    pub fn set_smart_shuffle(self: &Arc<Self>, on: bool) {
        {
            let mut i = lock(&self.inner);
            if on {
                i.queue.set_shuffle(true);
            } else {
                i.queue.remove_upcoming_recommended();
            }
            i.queue.smart = on;
            i.dirty = true;
        }
        self.emit_state();
        self.emit_queue();
        if on {
            self.blend_recommendations();
        }
    }

    /// Fetches recommendations for the playing list and blends them in.
    fn blend_recommendations(self: &Arc<Self>) {
        let (seeds, token) = {
            let i = lock(&self.inner);
            let mut seeds: Vec<String> = i
                .queue
                .upcoming_context()
                .filter(|e| !e.recommended && e.track.kind != sonora_common::TrackKind::Local)
                .map(|e| e.track.video_id.clone())
                .take(12)
                .collect();
            seeds.truncate(2);
            (seeds, i.token)
        };
        let Some(ytm) = self.app.state::<crate::state::AppState>().ytm.clone() else {
            return;
        };
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut recs: Vec<Track> = Vec::new();
            for id in &seeds {
                let watch = sonora_common::WatchSeed {
                    video_id: Some(id.clone()),
                    playlist_id: None,
                    params: None,
                };
                if let Ok(r) = ytm.get_watch_playlist(&watch, true, None).await {
                    recs.extend(r.tracks.into_iter().skip(1).take(8));
                }
            }
            if let Some(h) = me
                .database()
                .and_then(|db| db.read(sonora_library::hidden::get).ok())
            {
                recs = h.filter(recs);
            }
            // Only what fits the listener (no far-off languages or genres).
            if let Some(fit) = me.database().and_then(|db| {
                let now = sonora_common::cache::unix_now();
                db.read(move |c| sonora_library::fit::TasteFit::load(c, now))
                    .ok()
            }) {
                recs.retain(|t| fit.fits(t));
            }
            // Not what already played this session, nor what the list has.
            let listed: std::collections::HashSet<String> = {
                let i = lock(&me.inner);
                i.queue
                    .upcoming_context()
                    .chain(i.queue.current())
                    .flat_map(|e| Self::song_keys(&e.track))
                    .collect()
            };
            let mut seen = std::collections::HashSet::new();
            recs.retain(|t| {
                let keys = Self::song_keys(t);
                !me.heard_before(t)
                    && !keys.iter().any(|k| listed.contains(k))
                    && seen.insert(keys[1].clone())
            });
            recs.truncate(12);
            {
                let mut i = lock(&me.inner);
                if i.token != token || !i.queue.smart {
                    return;
                }
                i.queue.blend_in(recs, 4);
                i.dirty = true;
            }
            me.emit_queue();
            me.emit_state();
            me.prefetch_next();
        });
    }

    pub fn set_repeat(&self, mode: RepeatMode) {
        {
            let mut i = lock(&self.inner);
            i.queue.set_repeat(mode);
            i.dirty = true;
        }
        self.emit_state();
    }

    /// Runs a queue edit, then notifies and refreshes prefetching.
    pub fn edit_queue(&self, f: impl FnOnce(&mut Queue)) {
        {
            let mut i = lock(&self.inner);
            f(&mut i.queue);
            i.dirty = true;
        }
        self.emit_queue();
        self.emit_state();
        self.prefetch_next();
    }

    // ---------------------------------------------------------------- persistence

    /// Restores the saved queue (paused, at the saved position) without touching
    /// the audio device or the network.
    pub fn restore(&self, db: &Database) {
        let Ok(Some(json)) = db.read(|c| sonora_library::app_state::get(c, PERSIST_KEY)) else {
            return;
        };
        let Ok(snap) = serde_json::from_str::<Snapshot>(&json) else {
            tracing::warn!("ignoring unreadable player snapshot");
            return;
        };
        {
            let mut i = lock(&self.inner);
            i.queue = snap.queue;
            i.position_ms = snap.position_ms;
            i.last_pos_ms = snap.position_ms;
            i.duration_ms = i
                .queue
                .current()
                .and_then(|e| e.track.duration_ms)
                .unwrap_or(0);
            i.volume = snap.volume;
            i.muted = snap.muted;
            i.status = if i.queue.current().is_some() {
                PlaybackState::Paused
            } else {
                PlaybackState::Stopped
            };
        }
        self.apply_volume();
        self.emit_queue();
    }

    fn snapshot(&self) -> Option<String> {
        let mut i = lock(&self.inner);
        i.dirty = false;
        serde_json::to_string(&Snapshot {
            queue: i.queue.clone(),
            position_ms: i.position_ms,
            volume: i.volume,
            muted: i.muted,
        })
        .ok()
    }

    /// Saves the snapshot now (blocking); used on exit.
    pub fn save_now(&self) {
        let (Some(db), Some(json)) = (self.database(), self.snapshot()) else {
            return;
        };
        if let Err(e) =
            db.write_blocking(move |c| sonora_library::app_state::set(c, PERSIST_KEY, &json))
        {
            tracing::warn!("cannot save player state: {e}");
        }
    }

    /// Saves changes every 2 s at most (debounce), off the hot paths.
    pub fn spawn_persistence(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(PERSIST_EVERY).await;
                let Some(p) = weak.upgrade() else { break };
                if !lock(&p.inner).dirty {
                    continue;
                }
                if let (Some(db), Some(json)) = (p.database(), p.snapshot()) {
                    db.write_detached(move |c| {
                        sonora_library::app_state::set(c, PERSIST_KEY, &json)
                    });
                }
            }
        });
    }
}

/// Downloads the first bytes of a stream into the audio cache.
async fn prefetch_head(
    http: &reqwest::Client,
    cache: &AudioCache,
    id: &str,
    s: &sonora_common::stream::ResolvedStream,
) -> Result<(), String> {
    let end = sonora_cache::audio::HEAD_BYTES - 1;
    let mut req = http.get(&s.url).header("Range", format!("bytes=0-{end}"));
    for (k, v) in &s.headers {
        req = req.header(k, v);
    }
    let bytes = req
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;
    let ext = if s.mime.contains("webm") {
        "webm"
    } else {
        "m4a"
    };
    cache
        .store_head(id, ext, &bytes, s.content_length)
        .map_err(|e| e.to_string())
}
/// The list without repeated songs (same id, or same title and main
/// artist), keeping the chosen one; returns the chosen one's new index.
fn dedupe_songs(tracks: Vec<Track>, start: usize) -> (Vec<Track>, usize) {
    let mut seen = std::collections::HashSet::new();
    if let Some(t) = tracks.get(start) {
        seen.extend(Player::song_keys(t));
    }
    let mut kept = Vec::with_capacity(tracks.len());
    let mut new_start = 0;
    for (i, t) in tracks.into_iter().enumerate() {
        if i == start {
            new_start = kept.len();
            kept.push(t);
            continue;
        }
        let keys = Player::song_keys(&t);
        if keys.iter().any(|k| seen.contains(k)) {
            continue;
        }
        seen.extend(keys);
        kept.push(t);
    }
    (kept, new_start)
}

/// A stream URL googlevideo stopped serving (HTTP 403) during playback.
fn is_refused(message: &str) -> bool {
    message.contains("403")
}

/// The stream answered with nothing playable (an empty or cut response).
fn is_empty_answer(message: &str) -> bool {
    message.contains("no suitable format reader") || message.contains("reached EOF at 0")
}

/// Worth another try even though the engine didn't call it recoverable.
fn is_transient(message: &str) -> bool {
    is_empty_answer(message)
        || message.contains("error sending request")
        || message.contains("timed out")
        || message.contains("connection")
}

/// The video itself can't play (taken down, private, no formats).
fn is_unavailable(message: &str) -> bool {
    let m = message.to_lowercase();
    [
        "not playable",
        "unavailable",
        "no disponible",
        "retirado",
        "removed",
        "private video",
        "requested format is not available",
        "copyright",
    ]
    .iter()
    .any(|k| m.contains(k))
}

#[cfg(test)]
mod error_tests {
    use super::*;

    #[test]
    fn shuffle_plays_each_song_once() {
        let t = |id: &str, title: &str| Track {
            video_id: id.into(),
            title: title.into(),
            artists: vec![sonora_common::ArtistRef {
                id: None,
                name: "Morat".into(),
            }],
            album: None,
            duration_ms: None,
            thumbnail: None,
            explicit: false,
            kind: sonora_common::TrackKind::Song,
            year: None,
        };
        let list = vec![
            t("a", "Cómo te atreves"),
            t("b", "Besos en guerra"),
            t("a", "Cómo te atreves"),
            t("c", "Cómo Te Atreves (Official Video)"),
            t("d", "Yo contigo"),
        ];
        let (kept, start) = dedupe_songs(list, 1);
        let ids: Vec<&str> = kept.iter().map(|x| x.video_id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "d"]);
        assert_eq!(start, 1);
    }

    /// Messages from the installed app's logs (2026-10-14).
    #[test]
    fn real_errors_are_classified() {
        let empty = "decode error: unsupported or corrupt media: unsupported feature: core (probe): no suitable format reader found";
        assert!(is_transient(empty) && is_empty_answer(empty));
        let net = "network error: error sending request for url (https://www.youtube.com/youtubei/v1/player?prettyPrint=false)";
        assert!(is_transient(net) && !is_unavailable(net));
        let refused = "source error: decode error: download failed: HTTP status client error (403 Forbidden) for url (https://rr1---x.googlevideo.com/videoplayback)";
        assert!(is_refused(refused) && !is_unavailable(refused));
        let removed = "video not playable: ERROR: Se ha retirado debido a una solicitud de retirada por infracción de derechos de autor de Andina Music LLC";
        assert!(is_unavailable(removed) && !is_transient(removed));
        let format = "yt-dlp: ERROR: [youtube] 4AdukGKnDGk: Requested format is not available. Use --list-formats";
        assert!(is_unavailable(format));
    }
}
