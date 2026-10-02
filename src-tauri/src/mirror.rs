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
use sonora_library::{Database, collection, likes, mirror_store, tracks};
use sonora_sync::matcher::{self, Decision, Song};
use sonora_sync::mirror::{merge_list, merge_set, merge_text};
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
const EVERY: Duration = Duration::from_secs(5 * 60);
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
/// Largest cover Spotify accepts.
const MAX_COVER: usize = 256 * 1024;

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
}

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
    fn spend(&self) -> bool {
        self.budget
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |b| b.checked_sub(1))
            .is_ok()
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
    let mut m = merge_set(&base.items, &local_keys, &remote_keys);
    // Sent lately and not listed yet: send again instead of unliking here.
    let (protected, removals): (Vec<String>, Vec<String>) = m
        .pull_remove
        .drain(..)
        .partition(|k| base.pushed.contains_key(k));
    m.pull_remove = removals;
    m.push_add.extend(protected.iter().cloned());
    for k in &protected {
        if !m.merged.contains(k) {
            m.merged.push(k.clone());
        }
    }

    // Spotify ids of what goes there (searched once when unknown).
    let mut add_ids = Vec::new();
    let mut unsent = Vec::new();
    for v in &m.push_add {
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
            // No equivalent there (yet): keep it out of the base, so the next
            // run tries again instead of reading it as removed on Spotify.
            None => unsent.push(v.clone()),
        }
    }
    let remove_ids: Vec<String> = m
        .push_remove
        .iter()
        .filter_map(|v| spotify_of.get(v).cloned())
        .collect();
    let uris = |ids: &[String]| -> Vec<String> {
        ids.iter().map(|id| format!("spotify:track:{id}")).collect()
    };
    if !add_ids.is_empty() {
        ctx.sp.set_saved(&uris(&add_ids), true).await.map_err(err)?;
    }
    if !remove_ids.is_empty() {
        ctx.sp
            .set_saved(&uris(&remove_ids), false)
            .await
            .map_err(err)?;
    }
    ctx.count(&ctx.pushed, add_ids.len() + remove_ids.len());
    let changes: Vec<(Track, bool)> = m
        .pull_add
        .iter()
        .map(|k| (k, true))
        .chain(m.pull_remove.iter().map(|k| (k, false)))
        .filter_map(|(k, liked)| by_key.get(k).map(|t| (t.clone(), liked)))
        .collect();
    if !changes.is_empty() {
        ctx.count(&ctx.pulled, changes.len());
        ctx.db
            .write(move |c| {
                for (t, liked) in &changes {
                    likes::set_liked_on(c, t, SPOTIFY, *liked)?;
                }
                Ok(())
            })
            .await
            .map_err(err)?;
        changed(&ctx.app, LibraryScope::Likes, None);
    }
    let items: Vec<String> = m
        .merged
        .into_iter()
        .filter(|k| !unsent.contains(k))
        .collect();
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

/// The custom cover as a JPEG small enough for Spotify.
fn cover_jpeg(path: &str) -> Option<Vec<u8>> {
    let img = image::open(path).ok()?.thumbnail(640, 640).to_rgb8();
    for quality in [85u8, 70, 55, 40] {
        let mut out = Vec::new();
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
        if img.write_with_encoder(enc).is_ok() && out.len() <= MAX_COVER {
            return Some(out);
        }
    }
    None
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
    // Songs the library can't hold yet must never be dropped from Spotify.
    let remote_complete = remote_keys.len() == remote_tracks.len();
    // Local side: songs without an equivalent stay here, at the end.
    let l = local_id.to_owned();
    let local_tracks = ctx
        .db
        .read(move |c| playlists::all_tracks(c, &l))
        .map_err(err)?;
    let mut local_keys = Vec::new();
    let mut local_only = Vec::new();
    for t in local_tracks {
        match ctx.to_remote(&t).await {
            Some(sid) => {
                local_keys.push(sid.clone());
                by_key.entry(sid).or_insert(t);
            }
            None => local_only.push(t),
        }
    }
    let m = merge_list(&base.items, &local_keys, &remote_keys);
    if writable {
        if m.remote_reordered && !remote_complete {
            tracing::info!(
                playlist = remote.title,
                "order not sent: some of its songs have no equivalent here yet"
            );
        }
        if m.remote_reordered && remote_complete {
            ctx.sp
                .replace_tracks(&remote.id, &m.merged)
                .await
                .map_err(err)?;
            ctx.count(&ctx.pushed, 1);
        } else {
            if !m.push_remove.is_empty() {
                ctx.sp
                    .remove_tracks(&remote.id, &m.push_remove)
                    .await
                    .map_err(err)?;
            }
            if !m.push_add.is_empty() {
                ctx.sp
                    .add_tracks(&remote.id, &m.push_add)
                    .await
                    .map_err(err)?;
            }
            ctx.count(&ctx.pushed, m.push_add.len() + m.push_remove.len());
        }
    }
    // What the remote really has if it can't be written: its own list.
    let final_keys = if writable {
        m.merged.clone()
    } else {
        remote_keys.clone()
    };
    let local_now: Vec<String> = local_keys.clone();
    if final_keys != local_now {
        let mut ordered: Vec<Track> = final_keys
            .iter()
            .filter_map(|k| by_key.get(k).cloned())
            .collect();
        ordered.extend(local_only);
        let l = local_id.to_owned();
        ctx.db
            .write(move |c| playlists::set_items(c, &l, &ordered))
            .await
            .map_err(err)?;
        ctx.count(&ctx.pulled, 1);
        changed(
            &ctx.app,
            LibraryScope::PlaylistItems,
            Some(local_id.to_owned()),
        );
    }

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
    let mut local_cover = info.cover_path.as_deref().and_then(full);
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
                local_cover = full(&name);
                cover = local_cover.as_deref().and_then(cover_hash);
                remote_cover = Some(url.to_owned());
                ctx.count(&ctx.pulled, 1);
                changed(&ctx.app, LibraryScope::Playlists, Some(local_id.to_owned()));
            }
            Err(e) => tracing::debug!("cover not brought from Spotify: {e}"),
        }
    }
    if writable && let Some(path) = &local_cover {
        let hash = cover_hash(path);
        if hash.is_some() && hash != base.cover {
            let p = path.clone();
            let jpeg = tauri::async_runtime::spawn_blocking(move || cover_jpeg(&p))
                .await
                .ok()
                .flatten();
            if let Some(jpeg) = jpeg {
                match ctx.sp.set_playlist_cover(&remote.id, &jpeg).await {
                    Ok(()) => {
                        cover = hash;
                        ctx.count(&ctx.pushed, 1);
                    }
                    Err(e) => tracing::debug!("cover not sent: {e}"),
                }
            }
        }
    }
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
    let remote_ids: HashSet<String> = remote.iter().map(|p| p.id.clone()).collect();
    let owned = |p: &RemotePlaylist| match (me, p.owner.as_deref()) {
        (Some(me), Some(owner)) => me == owner,
        _ => true,
    };
    let local = ctx.db.read(playlists::list).map_err(err)?;
    let local_ids: HashSet<String> = local.iter().map(|p| p.id.clone()).collect();
    let states = ctx
        .db
        .read(|c| mirror_store::keys(c, "playlist"))
        .map_err(err)?;

    // Deleted here since the last sync: delete (unfollow) there too.
    for key in &states {
        if local_ids.contains(key) {
            continue;
        }
        let state: PlaylistState = ctx.read_state("playlist", key);
        if remote_ids.contains(&state.remote_id) {
            if let Err(e) = ctx.sp.delete_playlist(&state.remote_id).await {
                tracing::debug!("remote playlist not deleted: {e}");
                continue;
            }
            ctx.count(&ctx.pushed, 1);
        }
        let k = key.clone();
        ctx.db
            .write(move |c| mirror_store::remove(c, "playlist", &k))
            .await
            .map_err(err)?;
    }
    // Gone from the base (deleted on the phone): keep the local copy, unlinked.
    for p in &local {
        let Some(state) = states
            .contains(&p.id)
            .then(|| ctx.read_state::<PlaylistState>("playlist", &p.id))
        else {
            continue;
        };
        if !state.remote_id.is_empty() && !remote_ids.contains(&state.remote_id) {
            let id = p.id.clone();
            ctx.db
                .write(move |c| {
                    playlists::clear_remote_id(c, &id, RemoteService::Spotify)?;
                    mirror_store::remove(c, "playlist", &id)
                })
                .await
                .map_err(err)?;
            changed(&ctx.app, LibraryScope::Playlists, None);
        }
    }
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
        if let Err(e) = mirror_playlist(ctx, &local_id, rp, owned(rp)).await {
            tracing::warn!(playlist = rp.title, "mirror failed: {e}");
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
    let m = merge_set(&base.items, &local_keys, &remote_keys);
    let uris = |ids: &[String]| -> Vec<String> {
        ids.iter().map(|i| format!("spotify:album:{i}")).collect()
    };
    if !m.push_add.is_empty() {
        ctx.sp
            .set_saved(&uris(&m.push_add), true)
            .await
            .map_err(err)?;
    }
    if !m.push_remove.is_empty() {
        ctx.sp
            .set_saved(&uris(&m.push_remove), false)
            .await
            .map_err(err)?;
    }
    ctx.count(&ctx.pushed, m.push_add.len() + m.push_remove.len());
    let mut writes: Vec<(AlbumSummary, bool)> = Vec::new();
    for k in &m.pull_add {
        if let Some(ShelfItem::Album(a)) = from_remote.get(k) {
            writes.push((a.clone(), true));
        }
    }
    for k in &m.pull_remove {
        if let Some(a) = from_local.get(k) {
            writes.push((a.clone(), false));
        }
    }
    if !writes.is_empty() {
        ctx.count(&ctx.pulled, writes.len());
        ctx.db
            .write(move |c| {
                for (a, saved) in &writes {
                    collection::set_album_saved_on(c, a, SPOTIFY, *saved)?;
                }
                Ok(())
            })
            .await
            .map_err(err)?;
        changed(&ctx.app, LibraryScope::Albums, None);
    }
    ctx.write_state("albums", "", &SetState { items: m.merged })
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
    let m = merge_set(&base.items, &local_keys, &remote_keys);
    let uris = |ids: &[String]| -> Vec<String> {
        ids.iter().map(|i| format!("spotify:artist:{i}")).collect()
    };
    if !m.push_add.is_empty() {
        ctx.sp
            .set_saved(&uris(&m.push_add), true)
            .await
            .map_err(err)?;
    }
    if !m.push_remove.is_empty() {
        ctx.sp
            .set_saved(&uris(&m.push_remove), false)
            .await
            .map_err(err)?;
    }
    ctx.count(&ctx.pushed, m.push_add.len() + m.push_remove.len());
    let mut writes: Vec<(ArtistSummary, bool)> = Vec::new();
    for k in &m.pull_add {
        if let Some(ShelfItem::Artist(a)) = from_remote.get(k) {
            writes.push((a.clone(), true));
        }
    }
    for k in &m.pull_remove {
        if let Some(a) = from_local.get(k) {
            writes.push((a.clone(), false));
        }
    }
    if !writes.is_empty() {
        ctx.count(&ctx.pulled, writes.len());
        ctx.db
            .write(move |c| {
                for (a, followed) in &writes {
                    collection::set_artist_followed_on(c, a, SPOTIFY, *followed)?;
                }
                Ok(())
            })
            .await
            .map_err(err)?;
        changed(&ctx.app, LibraryScope::Artists, None);
    }
    ctx.write_state("artists", "", &SetState { items: m.merged })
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
        if !likes_only || pending > 0 {
            MORE.store(pending > 0, Ordering::Relaxed);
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
