//! Two-way mirror of the Spotify library (docs/specs/base-platform.md),
//! while Spotify is connected. Every few minutes, and shortly after a change
//! in the library, each collection is merged three ways against the state
//! after the last sync (`sonora_sync::mirror`), then the differences are
//! applied on both sides: likes, playlists (tracks, order, name,
//! description, cover, created and deleted ones), saved albums and followed
//! artists. Only what comes from Spotify (or was added for it) takes part:
//! the YouTube Music and Sonora parts of the library never leak into
//! Spotify unless the user uploads them. Tracks are translated with the
//! matcher; decisions are kept in `sync_matches`, so each song is searched
//! once.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sonora_common::{AlbumSummary, ArtistSummary, ShelfItem, Track, TrackKind};
use sonora_library::origins::SPOTIFY;
use sonora_library::playlists::{self, RemoteService};
use sonora_library::sync_store::{self, StoredMatch};
use sonora_library::{Database, app_state, collection, likes, mirror_store, tracks};
use sonora_sync::matcher::{self, Decision, Song};
use sonora_sync::mirror::{add_only, merge_text};
use sonora_sync::provider::{MusicProvider, RemotePlaylist, RemoteTrack};
use sonora_sync::spotify::{RemoteItem, SpotifyProvider};
use sonora_ytm::Ytm;
use sonora_ytm::search::SearchFilter;
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio::sync::Notify;

use crate::events::{LibraryChanged, LibraryScope};
use crate::state::AppState;

const PROVIDER: &str = "spotify";
const LIBRARY: &str = "sonora";
/// Between full runs (each walks every playlist: it must rest in between).
const EVERY: Duration = Duration::from_secs(10 * 60);
/// Wait after a local change before mirroring it (groups quick edits).
const DEBOUNCE: Duration = Duration::from_secs(20);
/// New songs searched per run (each costs one or two searches).
const MATCH_BUDGET: usize = 1500;
/// Songs searched at the same time.
const MATCH_CONCURRENCY: usize = 4;
/// A doubtful match (0.70–0.90) is taken without asking from this score.
const ACCEPT_DOUBTFUL: f64 = 0.80;
/// Songs without an equivalent are searched again after this long.
const RETRY_MISSES: i64 = 14 * 24 * 3600;
const MAX_LIKES: usize = 20_000;
/// Budget of the likes-only run ("Sync likes").
const LIKES_BUDGET: usize = 6000;
/// Failed searches in a row that pause matching for the rest of a run.
const MAX_FAILURES: usize = 3;

type Res<T> = Result<T, String>;

/// Progress and result of the mirror, for Settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct MirrorChanged {
    pub running: bool,
    /// Unix seconds of the last finished run.
    pub last_run: Option<i64>,
    /// Changes sent to the base in the last run.
    pub pushed: u32,
    /// Changes brought from the base in the last run.
    pub pulled: u32,
    /// Songs searched without finding an equivalent on the other side.
    pub unmatched: u32,
    /// Songs not searched yet (the next runs continue).
    pub pending: u32,
    pub error: Option<String>,
    /// Live progress of the current run's matching: searched so far / to search.
    pub match_done: u32,
    pub match_total: u32,
    /// The current run is the likes-only one (the "Sync likes" button).
    pub likes_only: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct SetState {
    items: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct PlaylistState {
    remote_id: String,
    items: Vec<String>,
    name: String,
    description: String,
    /// Hash of the custom cover last sent (or brought from Spotify).
    cover: Option<String>,
    /// Spotify cover URL last brought here.
    remote_cover: Option<String>,
}

struct Ctx {
    app: AppHandle,
    db: Arc<Database>,
    sp: SpotifyProvider,
    ytm: Ytm,
    budget: AtomicUsize,
    /// YouTube Music kept refusing searches: stop searching for this run.
    throttled: AtomicBool,
    /// Searches failed in a row (3 throttle the run; a success resets it).
    failures: AtomicUsize,
    pushed: AtomicUsize,
    pulled: AtomicUsize,
    /// Distinct songs without an equivalent, and not searched yet.
    unmatched: std::sync::Mutex<HashSet<String>>,
    pending: std::sync::Mutex<HashSet<String>>,
    /// Recovery run: both sides are united whatever the base says, so what
    /// a sync bug removed on one side comes back from the other.
    unite: bool,
}

/// Set once the recovery run (both sides united) finished cleanly.
const UNITED_KEY: &str = "repair.mirror_united";

/// What a Spotify track is in the library.
enum Local {
    Found(Track),
    /// Searched, no equivalent.
    Missing,
    /// Not searched yet (budget used up or searches refused).
    Pending,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Ctx {
    /// The base of a merge, or none in the recovery run (then both sides
    /// are united).
    fn base<'a>(&self, items: &'a [String]) -> &'a [String] {
        if self.unite { &[] } else { items }
    }

    fn spend(&self) -> bool {
        // Same as `fetch_update(.., |b| b.checked_sub(1))`, written out: that
        // method is deprecated in Rust 1.100 and its new name, `try_update`,
        // may not exist in the oldest Rust Sonora supports (1.95).
        let mut left = self.budget.load(Ordering::Relaxed);
        while let Some(next) = left.checked_sub(1) {
            match self.budget.compare_exchange_weak(
                left,
                next,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => return true,
                Err(now) => left = now,
            }
        }
        false
    }

    fn read_state<T: for<'de> Deserialize<'de> + Default>(&self, kind: &str, key: &str) -> T {
        let (k, key) = (kind.to_owned(), key.to_owned());
        self.db
            .read(move |c| mirror_store::get(c, &k, &key))
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    async fn write_state<T: Serialize>(&self, kind: &str, key: &str, value: &T) -> Res<()> {
        let data = serde_json::to_string(value).map_err(err)?;
        let (k, key) = (kind.to_owned(), key.to_owned());
        self.db
            .write(move |c| mirror_store::set(c, &k, &key, &data))
            .await
            .map_err(err)
    }

    async fn remember(
        &self,
        source_provider: &str,
        source: &str,
        target_provider: &str,
        target: &str,
    ) {
        let decision = StoredMatch {
            target_id: Some(target.to_owned()),
            score: Some(1.0),
            manual: false,
        };
        let (sp, s, tp) = (
            source_provider.to_owned(),
            source.to_owned(),
            target_provider.to_owned(),
        );
        let _ = self
            .db
            .write(move |c| sync_store::save_match(c, &sp, &s, &tp, &decision))
            .await;
    }

    /// The library track a Spotify track corresponds to. Each song is
    /// searched once: matches and misses are both remembered.
    async fn to_local(&self, r: &RemoteTrack) -> Local {
        let id = r.id.clone();
        let known = self
            .db
            .read(move |c| mirror_store::local_for(c, PROVIDER, &id))
            .ok()
            .flatten();
        if let Some(video) = known {
            let v = video.clone();
            if let Some(t) = self.db.read(move |c| tracks::get(c, &v)).ok().flatten() {
                return Local::Found(t);
            }
        } else {
            let id = r.id.clone();
            let missed = self
                .db
                .read(move |c| mirror_store::missed_at(c, PROVIDER, &id))
                .ok()
                .flatten();
            if missed.is_some_and(|at| sonora_common::cache::unix_now() - at < RETRY_MISSES) {
                return Local::Missing;
            }
        }
        if self.throttled.load(Ordering::Relaxed) || !self.spend() {
            return Local::Pending;
        }
        let song = Song::from(r);
        let query = matcher::query_for(&song, r.isrc.as_deref());
        let text = matcher::search_text(&query);
        let mut found: Vec<Track> = Vec::new();
        for (filter, n) in [(SearchFilter::Songs, 6), (SearchFilter::Videos, 3)] {
            match self.ytm.search(&text, Some(filter), None).await {
                Ok(page) => found.extend(
                    page.items
                        .into_iter()
                        .filter_map(|i| match i {
                            ShelfItem::Track(t) => Some(t),
                            _ => None,
                        })
                        .take(n),
                ),
                Err(e) => {
                    // Not a miss: try again on a later run.
                    tracing::debug!("match search failed: {e}");
                    if self.failures.fetch_add(1, Ordering::Relaxed) + 1 >= MAX_FAILURES {
                        self.throttled.store(true, Ordering::Relaxed);
                    }
                    return Local::Pending;
                }
            }
            self.failures.store(0, Ordering::Relaxed);
            // Videos only when the songs are not a sure match.
            let songs: Vec<Song> = found.iter().map(Song::from).collect();
            if matches!(
                matcher::decide(&matcher::rank(&song, &songs)),
                Decision::Auto(_)
            ) {
                break;
            }
        }
        let songs: Vec<Song> = found.iter().map(Song::from).collect();
        let best = match matcher::decide(&matcher::rank(&song, &songs)) {
            Decision::Auto(best) => Some(best),
            Decision::Review(top) => top.first().copied().filter(|b| b.score >= ACCEPT_DOUBTFUL),
            Decision::NotFound(_) => None,
        };
        let Some(track) = best.and_then(|b| found.get(b.index).cloned()) else {
            let miss = StoredMatch {
                target_id: None,
                score: None,
                manual: false,
            };
            let id = r.id.clone();
            let _ = self
                .db
                .write(move |c| sync_store::save_match(c, PROVIDER, &id, LIBRARY, &miss))
                .await;
            return Local::Missing;
        };
        let t = track.clone();
        let _ = self
            .db
            .write(move |c| tracks::upsert_tracks(c, std::slice::from_ref(&t)))
            .await;
        self.remember(PROVIDER, &r.id, LIBRARY, &track.video_id)
            .await;
        Local::Found(track)
    }

    /// Searches the unknown songs of `tracks` a few at a time, so the
    /// loops that follow find them already decided.
    async fn prematch(&self, tracks: &[RemoteTrack]) {
        use futures_util::StreamExt;
        let mut seen = HashSet::new();
        let todo: Vec<&RemoteTrack> = tracks.iter().filter(|t| seen.insert(&t.id)).collect();
        let total = todo.len();
        self.progress(0, total);
        let done = AtomicUsize::new(0);
        futures_util::stream::iter(todo)
            .for_each_concurrent(MATCH_CONCURRENCY, |r| {
                let done = &done;
                async move {
                    let _ = self.to_local(r).await;
                    let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                    if n.is_multiple_of(50) || n == total {
                        self.progress(n, total);
                    }
                }
            })
            .await;
    }

    /// Publishes the matching progress (Settings and Sync show it live).
    fn progress(&self, done: usize, total: usize) {
        if let Some(m) = self.app.try_state::<Arc<Mirror>>() {
            m.set(&self.app, |s| {
                s.match_done = done as u32;
                s.match_total = total as u32;
            });
        }
    }

    /// Notes a song that could not be brought over (yet).
    fn note(&self, r: &RemoteTrack, local: &Local) {
        let set = match local {
            Local::Found(_) => return,
            Local::Missing => &self.unmatched,
            Local::Pending => &self.pending,
        };
        set.lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(r.id.clone());
    }

    /// The Spotify track a library track corresponds to (searched once).
    async fn to_remote(&self, t: &Track) -> Option<String> {
        if t.kind == TrackKind::Local {
            return None;
        }
        let vid = t.video_id.clone();
        let known = self
            .db
            .read(move |c| mirror_store::remote_for(c, PROVIDER, &vid))
            .ok()
            .flatten();
        if known.is_some() {
            return known;
        }
        if !self.spend() {
            return None;
        }
        let song = Song::from(t);
        let query = matcher::query_for(&song, None);
        let found = self.sp.search_tracks(&query, 8).await.ok()?;
        let songs: Vec<Song> = found.iter().map(Song::from).collect();
        let Decision::Auto(best) = matcher::decide(&matcher::rank(&song, &songs)) else {
            return None;
        };
        let id = found.get(best.index)?.id.clone();
        self.remember(LIBRARY, &t.video_id, PROVIDER, &id).await;
        Some(id)
    }

    fn count(&self, counter: &AtomicUsize, n: usize) {
        counter.fetch_add(n, Ordering::Relaxed);
    }
}

// ------------------------------------------------------------------- likes

/// Base of the likes mirror, keyed by library song (video id).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct LikesState {
    items: Vec<String>,
    /// Songs liked here and sent to Spotify, and when: Spotify may take a
    /// while to list them (or list an equivalent id), so for a while their
    /// absence there is not an unlike.
    pushed: BTreeMap<String, i64>,
}

/// How long a like sent to Spotify is protected from looking "removed there".
const PUSH_GRACE_S: i64 = 2 * 24 * 3600;
/// Mirror state kind of Spotify playlists it lists but can't open, and
/// until when they are left alone.
const GONE: &str = "playlist_gone";
const GONE_WAIT_S: i64 = 7 * 24 * 3600;
/// Mirror state kind of liked Spotify songs with no equivalent here.
pub const UNMATCHED_LIKES: &str = "unmatched_like";

async fn mirror_likes(ctx: &Ctx) -> Res<()> {
    let remote = ctx.sp.saved_tracks(MAX_LIKES).await.map_err(err)?;
    ctx.prematch(&remote).await;
    // Keys are library songs, not Spotify ids: Spotify sometimes swaps a
    // song's id for an equivalent one (relinking), which compared by id
    // looked like an unlike there and removed the like here.
    let mut remote_keys = Vec::new();
    let mut spotify_of: HashMap<String, String> = HashMap::new();
    let mut by_key: HashMap<String, Track> = HashMap::new();
    let mut unmatched: Vec<RemoteTrack> = Vec::new();
    for r in &remote {
        match ctx.to_local(r).await {
            Local::Found(t) => {
                remote_keys.push(t.video_id.clone());
                spotify_of
                    .entry(t.video_id.clone())
                    .or_insert_with(|| r.id.clone());
                by_key.insert(t.video_id.clone(), t);
            }
            Local::Missing => {
                ctx.note(r, &Local::Missing);
                unmatched.push(r.clone());
            }
            other => ctx.note(r, &other),
        }
    }
    store_unmatched(ctx, &unmatched).await?;

    let liked = ctx
        .db
        .read(|c| likes::liked_ids_on(c, Some(SPOTIFY)))
        .map_err(err)?;
    let mut local_keys = Vec::new();
    for vid in liked {
        if !by_key.contains_key(&vid) {
            let v = vid.clone();
            let Some(t) = ctx.db.read(move |c| tracks::get(c, &v)).ok().flatten() else {
                continue;
            };
            by_key.insert(vid.clone(), t);
        }
        local_keys.push(vid);
    }

    let mut base: LikesState = ctx.read_state("likes_v2", "");
    if base.items.is_empty() {
        // First run with song keys: translate the old base (Spotify ids).
        let old: SetState = ctx.read_state("likes", "");
        let ids = old.items;
        base.items = ctx
            .db
            .read(move |c| {
                let mut out = Vec::new();
                for sid in &ids {
                    if let Some(v) = mirror_store::local_for(c, PROVIDER, sid)? {
                        out.push(v);
                    }
                }
                Ok(out)
            })
            .map_err(err)?;
    }
    let now = sonora_common::cache::unix_now();
    base.pushed.retain(|_, at| now - *at < PUSH_GRACE_S);
    // Add-only: a like missing on one side never unlikes it on the other
    // (it may just be a song not read or matched this time).
    let m = add_only(ctx.base(&base.items), &local_keys, &remote_keys);

    // Spotify ids of what goes there (searched once when unknown).
    let mut add_ids = Vec::new();
    let mut unsent: HashSet<String> = HashSet::new();
    for v in &m.push {
        let sid = match spotify_of.get(v) {
            Some(s) => Some(s.clone()),
            None => match by_key.get(v) {
                Some(t) => ctx.to_remote(t).await,
                None => None,
            },
        };
        match sid {
            Some(s) => {
                add_ids.push(s);
                base.pushed.insert(v.clone(), now);
            }
            // No equivalent there (yet): kept out of the base, so the next
            // run tries again.
            None => {
                unsent.insert(v.clone());
            }
        }
    }
    let uris = |ids: &[String]| -> Vec<String> {
        ids.iter().map(|id| format!("spotify:track:{id}")).collect()
    };
    if !add_ids.is_empty() {
        ctx.sp.set_saved(&uris(&add_ids), true).await.map_err(err)?;
    }
    ctx.count(&ctx.pushed, add_ids.len());
    let new_here: Vec<Track> = m
        .pull
        .iter()
        .filter_map(|k| by_key.get(k).cloned())
        .collect();
    if !new_here.is_empty() {
        ctx.count(&ctx.pulled, new_here.len());
        ctx.db
            .write(move |c| {
                for t in &new_here {
                    likes::set_liked_on(c, t, SPOTIFY, true)?;
                }
                Ok(())
            })
            .await
            .map_err(err)?;
        changed(&ctx.app, LibraryScope::Likes, None);
    }
    let items: Vec<String> = m.base.into_iter().filter(|k| !unsent.contains(k)).collect();
    ctx.write_state(
        "likes_v2",
        "",
        &LikesState {
            items,
            pushed: base.pushed,
        },
    )
    .await
}

/// Keeps the list of liked Spotify songs with no equivalent here (for the
/// manual review), replacing the previous one.
async fn store_unmatched(ctx: &Ctx, list: &[RemoteTrack]) -> Res<()> {
    let rows: Vec<(String, String)> = list
        .iter()
        .filter_map(|r| Some((r.id.clone(), serde_json::to_string(r).ok()?)))
        .collect();
    ctx.db
        .write(move |c| {
            let keep: HashSet<&str> = rows.iter().map(|(k, _)| k.as_str()).collect();
            for old in mirror_store::keys(c, UNMATCHED_LIKES)? {
                if !keep.contains(old.as_str()) {
                    mirror_store::remove(c, UNMATCHED_LIKES, &old)?;
                }
            }
            for (k, json) in &rows {
                // Skipped by the user in the review: not listed again.
                let skipped = sync_store::find_match(c, PROVIDER, k, LIBRARY)?
                    .is_some_and(|m| m.manual && m.target_id.is_none());
                if skipped {
                    mirror_store::remove(c, UNMATCHED_LIKES, k)?;
                } else {
                    mirror_store::set(c, UNMATCHED_LIKES, k, json)?;
                }
            }
            Ok(())
        })
        .await
        .map_err(err)
}

/// Progress of the likes import shown in its window (T5.40).
#[derive(Debug, Clone, Default, Serialize, Type, tauri_specta::Event)]
pub struct LikesImportProgress {
    /// `reading`, `matching`, `done` or `error`.
    pub phase: String,
    pub total: u32,
    pub done: u32,
    pub found: u32,
    pub missing: u32,
    /// The song just processed ("Title — Artist").
    pub current: Option<String>,
    /// Songs without an equivalent since the last event.
    pub failed: Vec<String>,
    pub error: Option<String>,
    /// Restore only: songs given back to Spotify so far (the rest of
    /// `found` was still there).
    pub restored: u32,
}

static IMPORTING: AtomicBool = AtomicBool::new(false);

/// Imports every liked Spotify song, one by one until none is left (no
/// search budget), saving each match at once and reporting every song.
pub async fn import_likes(app: &AppHandle) -> Res<()> {
    if IMPORTING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let result = import_likes_inner(app).await;
    IMPORTING.store(false, Ordering::SeqCst);
    RUNNING.store(false, Ordering::SeqCst);
    if let Err(e) = &result {
        let _ = LikesImportProgress {
            phase: "error".into(),
            error: Some(e.clone()),
            ..Default::default()
        }
        .emit(app);
    }
    result
}

/// A mirror context with no search budget, for the import and the restore
/// (the regular mirror steps aside while they run).
async fn unbounded_ctx(app: &AppHandle) -> Res<Ctx> {
    while RUNNING.swap(true, Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let db = app.state::<AppState>().db().await.map_err(|e| e.message)?;
    let ytm = app
        .state::<AppState>()
        .ytm
        .clone()
        .ok_or("catalog client unavailable")?;
    Ok(Ctx {
        app: app.clone(),
        db,
        sp: crate::spotify_account::provider(app)?,
        ytm,
        budget: AtomicUsize::new(usize::MAX),
        throttled: AtomicBool::new(false),
        failures: AtomicUsize::new(0),
        pushed: AtomicUsize::new(0),
        pulled: AtomicUsize::new(0),
        unmatched: std::sync::Mutex::default(),
        pending: std::sync::Mutex::default(),
        unite: false,
    })
}

async fn import_likes_inner(app: &AppHandle) -> Res<()> {
    let ctx = unbounded_ctx(app).await?;
    let mut p = LikesImportProgress {
        phase: "reading".into(),
        ..Default::default()
    };
    let _ = p.clone().emit(app);
    let remote = ctx.sp.saved_tracks(MAX_LIKES).await.map_err(err)?;
    p.phase = "matching".into();
    p.total = remote.len() as u32;
    let _ = p.clone().emit(app);

    let label = |r: &RemoteTrack| match r.artists.first() {
        Some(a) => format!("{} — {a}", r.title),
        None => r.title.clone(),
    };
    let mut found: Vec<Track> = Vec::new();
    let mut missing: Vec<RemoteTrack> = Vec::new();
    let mut batch: Vec<Track> = Vec::new();
    // A few songs at a time; each one is reported as soon as it is decided.
    for chunk in remote.chunks(MATCH_CONCURRENCY) {
        let decided =
            futures_util::future::join_all(chunk.iter().map(|r| match_until_decided(&ctx, r)))
                .await;
        for (r, local) in chunk.iter().zip(decided) {
            p.done += 1;
            p.current = Some(label(r));
            p.failed.clear();
            match local {
                Local::Found(t) => {
                    p.found += 1;
                    found.push(t.clone());
                    batch.push(t);
                }
                _ => {
                    p.missing += 1;
                    p.failed.push(label(r));
                    missing.push(r.clone());
                }
            }
            let _ = p.clone().emit(app);
        }
        // Matches are saved as they come (they show up in Liked at once).
        if batch.len() >= 25 {
            save_found_likes(&ctx, std::mem::take(&mut batch)).await?;
        }
    }
    save_found_likes(&ctx, batch).await?;
    store_unmatched(&ctx, &missing).await?;
    // The mirror's base now knows them: they are not "new" to push back.
    let mut base: LikesState = ctx.read_state("likes_v2", "");
    let mut items: HashSet<String> = base.items.drain(..).collect();
    items.extend(found.iter().map(|t| t.video_id.clone()));
    let mut items: Vec<String> = items.into_iter().collect();
    items.sort();
    ctx.write_state(
        "likes_v2",
        "",
        &LikesState {
            items,
            pushed: base.pushed,
        },
    )
    .await?;
    p.phase = "done".into();
    p.current = None;
    p.failed.clear();
    let _ = p.emit(app);
    Ok(())
}

/// Gives back to Spotify the liked songs a sync bug removed there
/// (2026-10-04): every like the Sonora account ever held (the cloud keeps
/// the rows it marked deleted), the likes here, the liked Spotify songs with
/// no equivalent, and, with `probable`, the Spotify songs matched before
/// that are in no playlist (most of them were likes). Only adds: songs
/// Spotify still has are not sent again (that would move them to the top).
/// The likes come back in Sonora too.
pub async fn restore_likes(app: &AppHandle, probable: bool) -> Res<()> {
    if IMPORTING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let result = restore_likes_inner(app, probable).await;
    IMPORTING.store(false, Ordering::SeqCst);
    RUNNING.store(false, Ordering::SeqCst);
    if let Err(e) = &result {
        let _ = LikesImportProgress {
            phase: "error".into(),
            error: Some(e.clone()),
            ..Default::default()
        }
        .emit(app);
    }
    result
}

/// One song to give back: a library song (searched on Spotify when its
/// equivalent is unknown) or a Spotify id already known.
enum ToRestore {
    Song(Track),
    Spotify { id: String, label: String },
}

async fn restore_likes_inner(app: &AppHandle, probable: bool) -> Res<()> {
    let ctx = unbounded_ctx(app).await?;
    let mut p = LikesImportProgress {
        phase: "reading".into(),
        ..Default::default()
    };
    let _ = p.clone().emit(app);
    let saved: HashSet<String> = ctx
        .sp
        .saved_tracks(MAX_LIKES)
        .await
        .map_err(err)?
        .into_iter()
        .map(|r| r.id)
        .collect();

    // Every like the account ever held, back in Sonora first.
    let cloud = match crate::cloud_sync::every_cloud_like(app).await {
        Ok(list) => list,
        Err(e) => {
            tracing::warn!("cloud likes not read for the restore: {e}");
            Vec::new()
        }
    };
    let mut todo: Vec<ToRestore> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let liked_here: HashSet<String> = ctx
        .db
        .read(likes::liked_ids)
        .map_err(err)?
        .into_iter()
        .collect();
    let back: Vec<(Track, Vec<String>)> = cloud
        .iter()
        .filter(|(t, _)| !liked_here.contains(&t.video_id))
        .cloned()
        .collect();
    if !back.is_empty() {
        ctx.db
            .write(move |c| {
                for (t, origins) in &back {
                    if origins.is_empty() {
                        likes::set_liked(c, t, true)?;
                    }
                    for o in origins {
                        likes::set_liked_on(c, t, o, true)?;
                    }
                }
                Ok(())
            })
            .await
            .map_err(err)?;
        changed(&ctx.app, LibraryScope::Likes, None);
    }
    for (t, _) in cloud {
        if seen.insert(t.video_id.clone()) {
            todo.push(ToRestore::Song(t));
        }
    }
    // The likes here and the mirror's last known likes.
    let base: LikesState = ctx.read_state("likes_v2", "");
    let ids: Vec<String> = liked_here
        .into_iter()
        .chain(base.items)
        .filter(|v| !seen.contains(v))
        .collect();
    let here: Vec<Track> = ctx
        .db
        .read(move |c| {
            let mut out = Vec::new();
            for id in &ids {
                if let Some(t) = tracks::get(c, id)? {
                    out.push(t);
                }
            }
            Ok(out)
        })
        .map_err(err)?;
    for t in here {
        if seen.insert(t.video_id.clone()) {
            todo.push(ToRestore::Song(t));
        }
    }
    // Liked Spotify songs with no equivalent here (their ids are known).
    let unmatched: Vec<RemoteTrack> = ctx
        .db
        .read(|c| {
            let mut out = Vec::new();
            for k in mirror_store::keys(c, UNMATCHED_LIKES)? {
                if let Some(json) = mirror_store::get(c, UNMATCHED_LIKES, &k)?
                    && let Ok(r) = serde_json::from_str::<RemoteTrack>(&json)
                {
                    out.push(r);
                }
            }
            Ok(out)
        })
        .map_err(err)?;
    let mut sids: HashSet<String> = HashSet::new();
    for r in unmatched {
        if sids.insert(r.id.clone()) {
            let label = match r.artists.first() {
                Some(a) => format!("{} — {a}", r.title),
                None => r.title.clone(),
            };
            todo.push(ToRestore::Spotify { id: r.id, label });
        }
    }
    if probable {
        for (id, label) in probable_lost_likes(&ctx).await? {
            if sids.insert(id.clone()) {
                todo.push(ToRestore::Spotify { id, label });
            }
        }
    }

    p.phase = "matching".into();
    p.total = todo.len() as u32;
    let _ = p.clone().emit(app);
    let mut queued: HashSet<String> = HashSet::new();
    let mut batch: Vec<String> = Vec::new();
    for chunk in todo.chunks(MATCH_CONCURRENCY) {
        let decided = futures_util::future::join_all(chunk.iter().map(|item| async {
            match item {
                ToRestore::Song(t) => (remote_until_decided(&ctx, t).await, song_label(t)),
                ToRestore::Spotify { id, label } => (Some(id.clone()), label.clone()),
            }
        }))
        .await;
        for (sid, label) in decided {
            p.done += 1;
            p.current = Some(label.clone());
            p.failed.clear();
            match sid {
                Some(sid) => {
                    p.found += 1;
                    if !saved.contains(&sid) && queued.insert(sid.clone()) {
                        batch.push(sid);
                    }
                }
                None => {
                    p.missing += 1;
                    p.failed.push(label);
                }
            }
            let _ = p.clone().emit(app);
        }
        if batch.len() >= 40 {
            save_on_spotify(&ctx, &mut batch, &mut p).await?;
        }
    }
    save_on_spotify(&ctx, &mut batch, &mut p).await?;
    p.phase = "done".into();
    p.current = None;
    p.failed.clear();
    let _ = p.emit(app);
    tracing::info!(
        restored = p.restored,
        found = p.found,
        missing = p.missing,
        "likes restored on Spotify"
    );
    Ok(())
}

fn song_label(t: &Track) -> String {
    let artists = t.artist_names();
    if artists.is_empty() {
        t.title.clone()
    } else {
        format!("{} — {artists}", t.title)
    }
}

async fn save_on_spotify(
    ctx: &Ctx,
    batch: &mut Vec<String>,
    p: &mut LikesImportProgress,
) -> Res<()> {
    if batch.is_empty() {
        return Ok(());
    }
    let uris: Vec<String> = batch
        .iter()
        .map(|id| format!("spotify:track:{id}"))
        .collect();
    ctx.sp.set_saved(&uris, true).await.map_err(err)?;
    p.restored += batch.len() as u32;
    batch.clear();
    Ok(())
}

/// The Spotify song of a library song, searching until there is an answer
/// (rate limits wait and try again). `None`: no equivalent on Spotify.
async fn remote_until_decided(ctx: &Ctx, t: &Track) -> Option<String> {
    if t.kind == TrackKind::Local {
        return None;
    }
    let vid = t.video_id.clone();
    if let Some(known) = ctx
        .db
        .read(move |c| mirror_store::remote_for(c, PROVIDER, &vid))
        .ok()
        .flatten()
    {
        return Some(known);
    }
    let song = Song::from(t);
    let query = matcher::query_for(&song, None);
    let mut tries = 0;
    let found = loop {
        match ctx.sp.search_tracks(&query, 8).await {
            Ok(found) => break found,
            Err(e) => {
                tries += 1;
                if tries > 5 {
                    tracing::debug!(video_id = t.video_id, "not searched on Spotify: {e}");
                    return None;
                }
                let wait = match e {
                    sonora_sync::provider::ProviderError::RateLimited(s) => s.max(5),
                    _ => 20,
                };
                tokio::time::sleep(Duration::from_secs(wait)).await;
            }
        }
    };
    let songs: Vec<Song> = found.iter().map(Song::from).collect();
    let Decision::Auto(best) = matcher::decide(&matcher::rank(&song, &songs)) else {
        return None;
    };
    let id = found.get(best.index)?.id.clone();
    ctx.remember(LIBRARY, &t.video_id, PROVIDER, &id).await;
    Some(id)
}

/// Spotify songs matched by an earlier sync that are in no playlist (here
/// or in the playlists' last known state on Spotify) and came from no
/// import: what is left are mostly the liked songs that were removed.
async fn probable_lost_likes(ctx: &Ctx) -> Res<Vec<(String, String)>> {
    let in_playlists: HashSet<String> = ctx
        .db
        .read(|c| {
            let mut out = HashSet::new();
            for k in mirror_store::keys(c, "playlist")? {
                if let Some(json) = mirror_store::get(c, "playlist", &k)?
                    && let Ok(st) = serde_json::from_str::<PlaylistState>(&json)
                {
                    out.extend(st.items);
                }
            }
            Ok(out)
        })
        .map_err(err)?;
    let rows: Vec<(String, String, String)> = ctx
        .db
        .read(|c| {
            let mut stmt = c.prepare(
                "SELECT m.source_id, t.title, t.artist_names FROM sync_matches m
                   JOIN tracks t ON t.id = m.target_id
                  WHERE m.source_provider = 'spotify' AND m.target_provider = 'sonora'
                    AND NOT EXISTS (SELECT 1 FROM playlist_items i WHERE i.track_id = m.target_id)
                    AND NOT EXISTS (SELECT 1 FROM sync_job_items j
                                     WHERE json_extract(j.source, '$.id') = m.source_id)",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .map_err(err)?;
    Ok(rows
        .into_iter()
        .filter(|(id, _, _)| !in_playlists.contains(id))
        .map(|(id, title, artists)| {
            let label = if artists.is_empty() {
                title
            } else {
                format!("{title} — {artists}")
            };
            (id, label)
        })
        .collect())
}

/// Searches one song until it has an answer: throttled searches wait and
/// try again, so every song ends as found or without an equivalent.
async fn match_until_decided(ctx: &Ctx, r: &RemoteTrack) -> Local {
    loop {
        match ctx.to_local(r).await {
            Local::Pending => {
                tokio::time::sleep(Duration::from_secs(20)).await;
                ctx.throttled.store(false, Ordering::Relaxed);
                ctx.failures.store(0, Ordering::Relaxed);
            }
            other => return other,
        }
    }
}

async fn save_found_likes(ctx: &Ctx, tracks: Vec<Track>) -> Res<()> {
    if tracks.is_empty() {
        return Ok(());
    }
    ctx.db
        .write(move |c| {
            for t in &tracks {
                likes::set_liked_on(c, t, SPOTIFY, true)?;
            }
            Ok(())
        })
        .await
        .map_err(err)?;
    changed(&ctx.app, LibraryScope::Likes, None);
    Ok(())
}

/// A liked Spotify song with no equivalent found here (manual review).
#[derive(Debug, Clone, Serialize, Type)]
pub struct UnmatchedLike {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub thumbnail: Option<String>,
}

/// Liked Spotify songs the mirror could not match, for the user to choose.
pub async fn unmatched_likes(app: &AppHandle) -> Res<Vec<UnmatchedLike>> {
    let db = app.state::<AppState>().db().await.map_err(|e| e.message)?;
    db.read(|c| {
        let mut out = Vec::new();
        for k in mirror_store::keys(c, UNMATCHED_LIKES)? {
            if let Some(json) = mirror_store::get(c, UNMATCHED_LIKES, &k)?
                && let Ok(r) = serde_json::from_str::<RemoteTrack>(&json)
            {
                out.push(UnmatchedLike {
                    id: r.id,
                    title: r.title,
                    artists: r.artists,
                    album: r.album,
                    duration_ms: r.duration_ms,
                    thumbnail: r.thumbnail,
                });
            }
        }
        out.sort_by(|a, b| {
            a.artists
                .first()
                .cmp(&b.artists.first())
                .then(a.title.cmp(&b.title))
        });
        Ok(out)
    })
    .map_err(err)
}

/// Searches YouTube Music for one unmatched like, scored against it.
pub async fn search_like(
    app: &AppHandle,
    id: &str,
    query: &str,
) -> Res<Vec<crate::sync_jobs::Candidate>> {
    let db = app.state::<AppState>().db().await.map_err(|e| e.message)?;
    let key = id.to_owned();
    let source: RemoteTrack = db
        .read(move |c| mirror_store::get(c, UNMATCHED_LIKES, &key))
        .map_err(err)?
        .and_then(|j| serde_json::from_str(&j).ok())
        .ok_or("song not in the review list")?;
    let ytm = app
        .state::<AppState>()
        .ytm
        .clone()
        .ok_or("catalog client unavailable")?;
    let song = Song::from(&source);
    let found = crate::sync_jobs::library_candidates(&ytm, query).await?;
    let mut out: Vec<crate::sync_jobs::Candidate> = found
        .iter()
        .map(|t| {
            crate::sync_jobs::Candidate::from_track(t, matcher::score_songs(&song, &Song::from(t)))
        })
        .collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    Ok(out)
}

/// The user's choice for an unmatched like: a song (liked here at once and
/// remembered for good) or `None` (skip it, not listed again).
pub async fn choose_like(app: &AppHandle, id: &str, track: Option<Track>) -> Res<()> {
    let db = app.state::<AppState>().db().await.map_err(|e| e.message)?;
    let key = id.to_owned();
    db.write(move |c| {
        let decision = StoredMatch {
            target_id: track.as_ref().map(|t| t.video_id.clone()),
            score: Some(1.0),
            manual: true,
        };
        sync_store::save_match(c, PROVIDER, &key, LIBRARY, &decision)?;
        if let Some(t) = &track {
            likes::set_liked_on(c, t, SPOTIFY, true)?;
        }
        mirror_store::remove(c, UNMATCHED_LIKES, &key)
    })
    .await
    .map_err(err)?;
    changed(app, LibraryScope::Likes, None);
    Ok(())
}

// --------------------------------------------------------------- playlists

fn cover_hash(path: &str) -> Option<String> {
    use sha2::{Digest, Sha256};
    let bytes = std::fs::read(path).ok()?;
    Some(
        Sha256::digest(&bytes)
            .iter()
            .take(12)
            .map(|b| format!("{b:02x}"))
            .collect(),
    )
}

async fn mirror_playlist(
    ctx: &Ctx,
    local_id: &str,
    remote: &RemotePlaylist,
    writable: bool,
) -> Res<()> {
    let base: PlaylistState = ctx.read_state("playlist", local_id);
    let base = if base.remote_id == remote.id {
        base
    } else {
        PlaylistState::default()
    };
    // Remote side.
    let remote_tracks = ctx.sp.get_playlist_tracks(&remote.id).await.map_err(err)?;
    ctx.prematch(&remote_tracks).await;
    let mut by_key: HashMap<String, Track> = HashMap::new();
    let mut remote_keys = Vec::new();
    for r in &remote_tracks {
        match ctx.to_local(r).await {
            Local::Found(t) => {
                remote_keys.push(r.id.clone());
                by_key.insert(r.id.clone(), t);
            }
            other => ctx.note(r, &other),
        }
    }
    // Local side: songs without an equivalent stay here, at the end.
    let l = local_id.to_owned();
    let local_tracks = ctx
        .db
        .read(move |c| playlists::all_tracks(c, &l))
        .map_err(err)?;
    let mut local_keys = Vec::new();
    for t in local_tracks {
        if let Some(sid) = ctx.to_remote(&t).await {
            local_keys.push(sid.clone());
            by_key.entry(sid).or_insert(t);
        }
    }
    // Add-only: a song missing on one side is never removed from the other
    // (it may just have no equivalent yet), and the order is never sent.
    let m = add_only(ctx.base(&base.items), &local_keys, &remote_keys);
    if writable && !m.push.is_empty() {
        ctx.sp.add_tracks(&remote.id, &m.push).await.map_err(err)?;
        ctx.count(&ctx.pushed, m.push.len());
    }
    let new_here: Vec<Track> = m
        .pull
        .iter()
        .filter_map(|k| by_key.get(k).cloned())
        .collect();
    if !new_here.is_empty() {
        let l = local_id.to_owned();
        ctx.db
            .write(move |c| playlists::add_items(c, &l, &new_here, None).map(|_| ()))
            .await
            .map_err(err)?;
        ctx.count(&ctx.pulled, 1);
        changed(
            &ctx.app,
            LibraryScope::PlaylistItems,
            Some(local_id.to_owned()),
        );
    }
    let final_keys = m.base;

    // Name, description and cover.
    let l = local_id.to_owned();
    let info = ctx
        .db
        .read(move |c| playlists::get(c, &l))
        .map_err(err)?
        .ok_or("playlist vanished")?;
    let local_desc = info.description.clone().unwrap_or_default();
    let remote_desc = remote.description.clone().unwrap_or_default();
    let base_name = if base.remote_id.is_empty() {
        remote.title.clone()
    } else {
        base.name.clone()
    };
    let base_desc = if base.remote_id.is_empty() {
        remote_desc.clone()
    } else {
        base.description.clone()
    };
    let name = merge_text(&base_name, &info.name, &remote.title).to_owned();
    let description = merge_text(&base_desc, &local_desc, &remote_desc).to_owned();
    if writable && (name != remote.title || description != remote_desc) {
        ctx.sp
            .update_playlist(&remote.id, &name, &description)
            .await
            .map_err(err)?;
        ctx.count(&ctx.pushed, 1);
    }
    if name != info.name || description != local_desc {
        let (l, n, d) = (local_id.to_owned(), name.clone(), description.clone());
        ctx.db
            .write(move |c| playlists::update(c, &l, Some(&n), Some(&d)))
            .await
            .map_err(err)?;
        ctx.count(&ctx.pulled, 1);
        changed(&ctx.app, LibraryScope::Playlists, Some(local_id.to_owned()));
    }
    let mut cover = base.cover.clone();
    let mut remote_cover = base.remote_cover.clone();
    let covers_dir = ctx.app.state::<AppState>().covers_dir.clone();
    // `cover_path` is a file name inside the covers directory.
    let full = |name: &str| {
        covers_dir
            .as_ref()
            .map(|d| d.join(name).to_string_lossy().into_owned())
    };
    let local_cover = info.cover_path.as_deref().and_then(full);
    // A custom cover set on Spotify comes here, unless the local one changed
    // since the last run (then the local one wins and goes there below).
    let local_untouched = local_cover.as_deref().map(cover_hash).unwrap_or(None) == base.cover
        || local_cover.is_none();
    if let Some(url) = remote.thumbnail.as_deref().filter(|u| is_custom_cover(u))
        && remote_cover.as_deref() != Some(url)
        && local_untouched
        && let Some(dir) = covers_dir.as_ref()
    {
        match fetch_cover(url, dir).await {
            Ok(name) => {
                let (l, n) = (local_id.to_owned(), name.clone());
                ctx.db
                    .write(move |c| playlists::set_cover(c, &l, Some(&n)))
                    .await
                    .map_err(err)?;
                if let Some(old) = &info.cover_path {
                    let _ = std::fs::remove_file(dir.join(old));
                }
                cover = full(&name).as_deref().and_then(cover_hash);
                remote_cover = Some(url.to_owned());
                ctx.count(&ctx.pulled, 1);
                changed(&ctx.app, LibraryScope::Playlists, Some(local_id.to_owned()));
            }
            Err(e) => tracing::debug!("cover not brought from Spotify: {e}"),
        }
    }
    // Covers are never sent to Spotify: re-encoded, they looked pixelated.
    ctx.write_state(
        "playlist",
        local_id,
        &PlaylistState {
            remote_id: remote.id.clone(),
            items: final_keys,
            name,
            description,
            cover,
            remote_cover,
        },
    )
    .await
}

/// Spotify's own mosaics (four album covers) are not a custom cover: Sonora
/// draws its own from the songs.
fn is_custom_cover(url: &str) -> bool {
    !url.contains("mosaic.scdn.co")
}

/// Downloads a cover into the covers directory; returns its file name.
async fn fetch_cover(url: &str, dir: &std::path::Path) -> Res<String> {
    let res = sonora_common::http::client()
        .get(url)
        .send()
        .await
        .map_err(err)?
        .error_for_status()
        .map_err(err)?;
    let bytes = res.bytes().await.map_err(err)?;
    if bytes.len() > crate::commands::library::MAX_COVER_BYTES {
        return Err("cover too large".into());
    }
    let ext = crate::commands::library::cover_extension(&bytes).ok_or("unsupported image")?;
    let name = format!("{}.{ext}", playlists::new_id());
    let path = dir.join(&name);
    tauri::async_runtime::spawn_blocking(move || std::fs::write(path, bytes))
        .await
        .map_err(err)?
        .map_err(err)?;
    Ok(name)
}

async fn mirror_playlists(ctx: &Ctx, me: Option<&str>) -> Res<()> {
    let remote = ctx.sp.list_playlists().await.map_err(err)?;
    let owned = |p: &RemotePlaylist| match (me, p.owner.as_deref()) {
        (Some(me), Some(owner)) => me == owner,
        _ => true,
    };
    let local = ctx.db.read(playlists::list).map_err(err)?;
    let states = ctx
        .db
        .read(|c| mirror_store::keys(c, "playlist"))
        .map_err(err)?;

    // A playlist deleted here, or gone from Spotify, is left alone on the
    // other side: Sonora never deletes (or unlinks) playlists.
    // Every playlist of the base, linked to (or created as) a local one.
    for rp in &remote {
        let (rid, title, desc) = (rp.id.clone(), rp.title.clone(), rp.description.clone());
        let local_id = ctx
            .db
            .write(move |c| {
                if let Some(l) = playlists::find_linked(c, RemoteService::Spotify, &rid)? {
                    return Ok(l);
                }
                let l = playlists::create(c, &title, desc.as_deref())?;
                playlists::set_remote_id(c, &l, RemoteService::Spotify, &rid)?;
                Ok(l)
            })
            .await
            .map_err(err)?;
        // Spotify lists playlists it can't open (a deleted Blend, one made
        // private): they wait a week instead of failing every run.
        let gone_until: i64 = ctx
            .db
            .read({
                let id = rp.id.clone();
                move |c| mirror_store::get(c, GONE, &id)
            })
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if gone_until > sonora_common::cache::unix_now() {
            continue;
        }
        if let Err(e) = mirror_playlist(ctx, &local_id, rp, owned(rp)).await {
            if e.contains("not found") {
                let (id, until) = (
                    rp.id.clone(),
                    (sonora_common::cache::unix_now() + GONE_WAIT_S).to_string(),
                );
                let _ = ctx
                    .db
                    .write(move |c| mirror_store::set(c, GONE, &id, &until))
                    .await;
                tracing::info!(
                    playlist = rp.title,
                    "Spotify can't open it: retried in a week"
                );
            } else {
                tracing::warn!(playlist = rp.title, "mirror failed: {e}");
            }
        }
    }
    // Playlists uploaded to Spotify from Sonora: create them there.
    for p in &local {
        let linked = p.system.is_some()
            || p.smart.is_some()
            || !p.origins.iter().any(|o| o == SPOTIFY)
            || states.contains(&p.id)
            || ctx
                .db
                .read({
                    let id = p.id.clone();
                    move |c| playlists::remote_id(c, &id, RemoteService::Spotify)
                })
                .ok()
                .flatten()
                .is_some();
        if linked {
            continue;
        }
        let description = p.description.clone().unwrap_or_default();
        let rid = ctx
            .sp
            .create_playlist(&p.name, &description, false)
            .await
            .map_err(err)?;
        let (id, r) = (p.id.clone(), rid.clone());
        ctx.db
            .write(move |c| playlists::set_remote_id(c, &id, RemoteService::Spotify, &r))
            .await
            .map_err(err)?;
        ctx.count(&ctx.pushed, 1);
        let rp = RemotePlaylist {
            id: rid,
            title: p.name.clone(),
            description: p.description.clone(),
            track_count: Some(0),
            thumbnail: None,
            owner: me.map(str::to_owned),
        };
        if let Err(e) = mirror_playlist(ctx, &p.id, &rp, true).await {
            tracing::warn!(playlist = p.name, "mirror failed: {e}");
        }
    }
    Ok(())
}

// --------------------------------------------------- albums and artists

/// YouTube Music album or artist for a Spotify one (searched once).
async fn catalog_for(ctx: &Ctx, kind: &str, item: &RemoteItem) -> Option<ShelfItem> {
    let provider = format!("{PROVIDER}_{kind}");
    let text = if item.artists.is_empty() {
        item.name.clone()
    } else {
        format!("{} {}", item.name, item.artists.join(" "))
    };
    let known = {
        let (p, id) = (provider.clone(), item.id.clone());
        ctx.db
            .read(move |c| mirror_store::local_for(c, &p, &id))
            .ok()
            .flatten()
    };
    if known.is_none() && !ctx.spend() {
        return None;
    }
    let filter = if kind == "album" {
        SearchFilter::Albums
    } else {
        SearchFilter::Artists
    };
    let page = ctx.ytm.search(&text, Some(filter), None).await.ok()?;
    let found = page.items.into_iter().find(|i| match (i, &known) {
        (ShelfItem::Album(a), Some(k)) => &a.id == k,
        (ShelfItem::Artist(a), Some(k)) => &a.id == k,
        (ShelfItem::Album(a), None) => matcher::sim(&a.title, &item.name) >= 0.85,
        (ShelfItem::Artist(a), None) => matcher::sim(&a.name, &item.name) >= 0.9,
        _ => false,
    })?;
    let id = match &found {
        ShelfItem::Album(a) => a.id.clone(),
        ShelfItem::Artist(a) => a.id.clone(),
        _ => return None,
    };
    if known.is_none() {
        ctx.remember(&provider, &item.id, LIBRARY, &id).await;
    }
    Some(found)
}

/// Spotify album or artist for a library one (searched once).
async fn remote_item_for(
    ctx: &Ctx,
    kind: &str,
    id: &str,
    name: &str,
    artist: &str,
) -> Option<String> {
    let provider = format!("{PROVIDER}_{kind}");
    let (p, i) = (provider.clone(), id.to_owned());
    if let Some(found) = ctx
        .db
        .read(move |c| mirror_store::remote_for(c, &p, &i))
        .ok()
        .flatten()
    {
        return Some(found);
    }
    if !ctx.spend() {
        return None;
    }
    let q = if artist.is_empty() {
        name.to_owned()
    } else {
        format!("{name} {artist}")
    };
    let found = ctx.sp.search_items(kind, &q).await.ok()?;
    let best = found
        .into_iter()
        .find(|x| matcher::sim(&x.name, name) >= 0.85)?;
    ctx.remember(LIBRARY, id, &provider, &best.id).await;
    Some(best.id)
}

async fn mirror_albums(ctx: &Ctx) -> Res<()> {
    let remote = ctx.sp.saved_albums().await.map_err(err)?;
    let mut remote_keys = Vec::new();
    let mut from_remote: HashMap<String, ShelfItem> = HashMap::new();
    for r in &remote {
        if let Some(item) = catalog_for(ctx, "album", r).await {
            remote_keys.push(r.id.clone());
            from_remote.insert(r.id.clone(), item);
        }
    }
    let saved = ctx
        .db
        .read(|c| collection::saved_albums_on(c, Some(SPOTIFY)))
        .map_err(err)?;
    let mut local_keys = Vec::new();
    let mut from_local: HashMap<String, AlbumSummary> = HashMap::new();
    for a in saved {
        let artist = a
            .artists
            .first()
            .map(|x| x.name.clone())
            .unwrap_or_default();
        if let Some(sid) = remote_item_for(ctx, "album", &a.id, &a.title, &artist).await {
            local_keys.push(sid.clone());
            from_local.insert(sid, a);
        }
    }
    let base: SetState = ctx.read_state("albums", "");
    // Add-only, like the likes.
    let m = add_only(ctx.base(&base.items), &local_keys, &remote_keys);
    let uris = |ids: &[String]| -> Vec<String> {
        ids.iter().map(|i| format!("spotify:album:{i}")).collect()
    };
    if !m.push.is_empty() {
        ctx.sp.set_saved(&uris(&m.push), true).await.map_err(err)?;
    }
    ctx.count(&ctx.pushed, m.push.len());
    let mut writes: Vec<AlbumSummary> = Vec::new();
    for k in &m.pull {
        if let Some(ShelfItem::Album(a)) = from_remote.get(k) {
            writes.push(a.clone());
        }
    }
    if !writes.is_empty() {
        ctx.count(&ctx.pulled, writes.len());
        ctx.db
            .write(move |c| {
                for a in &writes {
                    collection::set_album_saved_on(c, a, SPOTIFY, true)?;
                }
                Ok(())
            })
            .await
            .map_err(err)?;
        changed(&ctx.app, LibraryScope::Albums, None);
    }
    ctx.write_state("albums", "", &SetState { items: m.base })
        .await
}

async fn mirror_artists(ctx: &Ctx) -> Res<()> {
    let remote = ctx.sp.followed_artists().await.map_err(err)?;
    let mut remote_keys = Vec::new();
    let mut from_remote: HashMap<String, ShelfItem> = HashMap::new();
    for r in &remote {
        if let Some(item) = catalog_for(ctx, "artist", r).await {
            remote_keys.push(r.id.clone());
            from_remote.insert(r.id.clone(), item);
        }
    }
    let followed = ctx
        .db
        .read(|c| collection::followed_artists_on(c, Some(SPOTIFY)))
        .map_err(err)?;
    let mut local_keys = Vec::new();
    let mut from_local: HashMap<String, ArtistSummary> = HashMap::new();
    for a in followed {
        if let Some(sid) = remote_item_for(ctx, "artist", &a.id, &a.name, "").await {
            local_keys.push(sid.clone());
            from_local.insert(sid, a);
        }
    }
    let base: SetState = ctx.read_state("artists", "");
    // Add-only, like the likes.
    let m = add_only(ctx.base(&base.items), &local_keys, &remote_keys);
    let uris = |ids: &[String]| -> Vec<String> {
        ids.iter().map(|i| format!("spotify:artist:{i}")).collect()
    };
    if !m.push.is_empty() {
        ctx.sp.set_saved(&uris(&m.push), true).await.map_err(err)?;
    }
    ctx.count(&ctx.pushed, m.push.len());
    let mut writes: Vec<ArtistSummary> = Vec::new();
    for k in &m.pull {
        if let Some(ShelfItem::Artist(a)) = from_remote.get(k) {
            writes.push(a.clone());
        }
    }
    if !writes.is_empty() {
        ctx.count(&ctx.pulled, writes.len());
        ctx.db
            .write(move |c| {
                for a in &writes {
                    collection::set_artist_followed_on(c, a, SPOTIFY, true)?;
                }
                Ok(())
            })
            .await
            .map_err(err)?;
        changed(&ctx.app, LibraryScope::Artists, None);
    }
    ctx.write_state("artists", "", &SetState { items: m.base })
        .await
}

// ------------------------------------------------------------------ runner

fn changed(app: &AppHandle, scope: LibraryScope, playlist_id: Option<String>) {
    if let Err(e) = (LibraryChanged { scope, playlist_id }).emit(app) {
        tracing::debug!("cannot emit library change: {e}");
    }
}

/// The connected Spotify account's name, if any.
fn spotify_user(app: &AppHandle) -> Option<Option<String>> {
    let state = app.try_state::<AppState>()?;
    let s = state.settings.lock().ok()?;
    s.accounts
        .spotify_user
        .is_some()
        .then(|| s.accounts.spotify_user.clone())
}

static RUNNING: AtomicBool = AtomicBool::new(false);
/// The last run used its whole search budget: there is more to match.
static MORE: AtomicBool = AtomicBool::new(false);
/// Wait before the next run while a big library is still being matched.
const CATCH_UP: Duration = Duration::from_secs(15);

pub struct Mirror {
    kick: Notify,
    status: std::sync::Mutex<MirrorChanged>,
}

impl Mirror {
    pub fn status(&self) -> MirrorChanged {
        self.status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    fn set(&self, app: &AppHandle, f: impl FnOnce(&mut MirrorChanged)) {
        let s = {
            let mut s = self.status.lock().unwrap_or_else(|p| p.into_inner());
            f(&mut s);
            s.clone()
        };
        let _ = s.emit(app);
    }

    /// Asks for a run soon (after a local change).
    pub fn kick(&self) {
        self.kick.notify_one();
    }
}

/// One full mirror run. Returns an error message if a collection failed.
pub async fn run_once(app: &AppHandle) -> Res<()> {
    run(app, false).await
}

/// Only the likes, with a bigger search budget (the "Sync likes" button).
pub async fn run_likes(app: &AppHandle) -> Res<()> {
    run(app, true).await
}

async fn run(app: &AppHandle, likes_only: bool) -> Res<()> {
    let Some(me) = spotify_user(app) else {
        return Ok(());
    };
    if likes_only {
        // The button waits for a run in progress instead of doing nothing.
        let until = std::time::Instant::now() + Duration::from_secs(15 * 60);
        while RUNNING.swap(true, Ordering::SeqCst) {
            if std::time::Instant::now() > until {
                return Err("another sync is still running".into());
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    } else if RUNNING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let mirror = app.try_state::<Arc<Mirror>>().map(|m| m.inner().clone());
    if let Some(m) = &mirror {
        m.set(app, |s| {
            s.running = true;
            s.error = None;
            s.likes_only = likes_only;
            s.match_done = 0;
            s.match_total = 0;
        });
    }
    let result = async {
        let db = app.state::<AppState>().db().await.map_err(|e| e.message)?;
        let united = db.read(|c| app_state::get(c, UNITED_KEY)).map_err(err)?;
        let ytm = app
            .state::<AppState>()
            .ytm
            .clone()
            .ok_or("catalog client unavailable")?;
        let ctx = Ctx {
            app: app.clone(),
            db,
            sp: crate::spotify_account::provider(app)?,
            ytm,
            budget: AtomicUsize::new(if likes_only {
                LIKES_BUDGET
            } else {
                MATCH_BUDGET
            }),
            throttled: AtomicBool::new(false),
            failures: AtomicUsize::new(0),
            pushed: AtomicUsize::new(0),
            pulled: AtomicUsize::new(0),
            unmatched: std::sync::Mutex::default(),
            pending: std::sync::Mutex::default(),
            unite: !likes_only && united.is_none(),
        };
        let mut errors = Vec::new();
        if let Err(e) = mirror_likes(&ctx).await {
            errors.push(format!("likes: {e}"));
        }
        if !likes_only {
            if let Err(e) = mirror_playlists(&ctx, me.as_deref()).await {
                errors.push(format!("playlists: {e}"));
            }
            if let Err(e) = mirror_albums(&ctx).await {
                errors.push(format!("albums: {e}"));
            }
            if let Err(e) = mirror_artists(&ctx).await {
                errors.push(format!("artists: {e}"));
            }
        }
        let size = |set: &std::sync::Mutex<HashSet<String>>| {
            set.lock().unwrap_or_else(|p| p.into_inner()).len() as u32
        };
        let pending = size(&ctx.pending);
        if ctx.unite && errors.is_empty() && pending == 0 {
            ctx.db
                .write(|c| app_state::set(c, UNITED_KEY, "1"))
                .await
                .map_err(err)?;
        }
        // Run again soon only if this run made progress (it searched and was
        // not throttled); otherwise rest: back-to-back runs that change
        // nothing were the "endless sync" (T5.40).
        let budget = if likes_only {
            LIKES_BUDGET
        } else {
            MATCH_BUDGET
        };
        let searched = budget - ctx.budget.load(Ordering::Relaxed).min(budget);
        let progress = searched > 0 && !ctx.throttled.load(Ordering::Relaxed);
        if !likes_only || pending > 0 {
            MORE.store(pending > 0 && progress, Ordering::Relaxed);
        }
        let counts = (
            ctx.pushed.load(Ordering::Relaxed) as u32,
            ctx.pulled.load(Ordering::Relaxed) as u32,
            size(&ctx.unmatched),
            pending,
        );
        Ok::<_, String>((counts, errors))
    }
    .await;
    RUNNING.store(false, Ordering::SeqCst);
    let (outcome, error) = match result {
        Ok((counts, errors)) if errors.is_empty() => (Some(counts), None),
        Ok((counts, errors)) => (Some(counts), Some(errors.join("; "))),
        Err(e) => (None, Some(e)),
    };
    if let Some(m) = &mirror {
        m.set(app, |s| {
            s.running = false;
            s.likes_only = false;
            s.last_run = Some(sonora_common::cache::unix_now());
            if let Some((pushed, pulled, unmatched, pending)) = outcome {
                s.pushed = pushed;
                s.pulled = pulled;
                s.unmatched = unmatched;
                s.pending = pending;
            }
            s.error.clone_from(&error);
        });
    }
    match error {
        Some(e) => {
            tracing::warn!("mirror: {e}");
            Err(e)
        }
        None => Ok(()),
    }
}

/// Runs the mirror every few minutes, and shortly after local changes.
pub fn start(app: &AppHandle) {
    let mirror = Arc::new(Mirror {
        kick: Notify::new(),
        status: std::sync::Mutex::default(),
    });
    app.manage(mirror.clone());
    // Local edits schedule a run (mirror runs emit these too: ignored while running).
    let kicker = mirror.clone();
    LibraryChanged::listen(app, move |_| {
        if !RUNNING.load(Ordering::Relaxed) {
            kicker.kick();
        }
    });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Let the app start first.
        tokio::time::sleep(Duration::from_secs(30)).await;
        loop {
            let _ = run_once(&app).await;
            let wait = if MORE.load(Ordering::Relaxed) {
                CATCH_UP
            } else {
                EVERY
            };
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                () = mirror.kick.notified() => {
                    tokio::time::sleep(DEBOUNCE).await;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_round_trip_as_json() {
        let s = PlaylistState {
            remote_id: "p1".into(),
            items: vec!["a".into(), "b".into()],
            name: "Mix".into(),
            description: String::new(),
            cover: Some("abc".into()),
            remote_cover: None,
        };
        let json = serde_json::to_string(&s).unwrap();
        let back: PlaylistState = serde_json::from_str(&json).unwrap();
        assert_eq!(back.items, s.items);
        assert_eq!(back.cover, s.cover);
        // Older or partial data falls back to an empty base.
        let empty: PlaylistState = serde_json::from_str("{}").unwrap_or_default();
        assert!(empty.items.is_empty());
    }

    #[test]
    fn spotify_mosaics_are_not_custom_covers() {
        assert!(!is_custom_cover(
            "https://mosaic.scdn.co/640/ab67616d0000b273"
        ));
        assert!(is_custom_cover(
            "https://image-cdn-ak.spotifycdn.com/image/ab67706c0000"
        ));
    }

    #[test]
    fn covers_are_hashed_by_content() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.png");
        let b = dir.path().join("b.png");
        std::fs::write(&a, b"one").unwrap();
        std::fs::write(&b, b"two").unwrap();
        assert_ne!(
            cover_hash(a.to_str().unwrap()),
            cover_hash(b.to_str().unwrap())
        );
        assert_eq!(cover_hash("missing-file"), None);
    }
}
