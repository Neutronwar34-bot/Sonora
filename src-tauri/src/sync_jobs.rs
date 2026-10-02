//! Sync jobs (docs/specs/sync.md, "Trabajos"): import a playlist from a
//! service into the library, or export a library playlist to a service.
//! Phases: read the source → match (4 at a time) → review (when there are
//! doubtful matches and the user did not pick "automatic only") → write.
//! Everything is stored as it advances (`sync_jobs`, `sync_job_items`), so a
//! job resumes after closing the app; quota and rate limits pause it and a
//! background loop retries later. Decisions are kept in `sync_matches`.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sonora_common::{ArtistRef, ShelfItem, Thumb, Track, TrackKind};
use sonora_library::Database;
use sonora_library::playlists::{self, RemoteService};
use sonora_library::sync_store::{self, ItemRow, JobRow, StoredMatch};
use sonora_sync::matcher::{self, Decision, Ranked, Song};
use sonora_sync::provider::{
    LOCAL_PROVIDER, MusicProvider, ProviderError, RemotePlaylist, RemoteTrack, TrackQuery,
};
use sonora_sync::spotify_public::SpotifyPublic;
use sonora_sync::ytm_provider::YtmProvider;
use sonora_ytm::Ytm;
use sonora_ytm::search::SearchFilter;
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::events::{LibraryChanged, LibraryScope};
use crate::state::AppState;

/// Tracks matched at the same time.
const PARALLEL: usize = 4;
/// Tracks written per request (and saved as written after each one).
const WRITE_CHUNK: usize = 50;
/// How often paused jobs are retried.
const RETRY_EVERY: Duration = Duration::from_secs(15 * 60);
/// The local library in `sync_matches`.
const LIBRARY: &str = "sonora";

// ------------------------------------------------------------------- types

#[derive(Debug, Clone, Serialize, Type)]
pub struct ProviderStatus {
    /// `ytm`, `spotify`, `spotify_public` or `youtube`.
    pub key: String,
    pub connected: bool,
    /// Can list the user's playlists (otherwise a link or id is pasted).
    pub can_list: bool,
    /// Can be the target of an export.
    pub can_write: bool,
}

/// A possible match for a source track.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct Candidate {
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub thumbnail: Option<String>,
    pub video: bool,
    pub score: f64,
    /// The full track when the target is the library (imports).
    pub track: Option<Track>,
}

impl Candidate {
    pub(crate) fn from_track(t: &Track, score: f64) -> Self {
        Self {
            id: t.video_id.clone(),
            title: t.title.clone(),
            artists: t.artists.iter().map(|a| a.name.clone()).collect(),
            album: t.album.as_ref().map(|a| a.title.clone()),
            duration_ms: t.duration_ms,
            thumbnail: t.thumbnail.as_ref().map(|th| th.url.clone()),
            video: t.kind == TrackKind::Video,
            score,
            track: Some(t.clone()),
        }
    }

    fn from_remote(r: &RemoteTrack, score: f64) -> Self {
        Self {
            id: r.id.clone(),
            title: r.title.clone(),
            artists: r.artists.clone(),
            album: r.album.clone(),
            duration_ms: r.duration_ms,
            thumbnail: r.thumbnail.clone(),
            video: r.kind == sonora_sync::provider::RemoteKind::Video,
            score,
            track: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct JobView {
    pub id: i64,
    /// `import` or `export`.
    pub direction: String,
    pub provider: String,
    pub source_id: String,
    pub source_name: String,
    pub target_id: Option<String>,
    /// `reading`, `matching`, `review`, `writing`, `done`, `failed`, `cancelled`.
    pub state: String,
    pub only_auto: bool,
    pub total: i64,
    pub matched: i64,
    pub review: i64,
    pub not_found: i64,
    pub written: i64,
    /// Why the job stopped or is waiting (`quota`, `rate_limited`, `forbidden: …`).
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl From<JobRow> for JobView {
    fn from(j: JobRow) -> Self {
        Self {
            id: j.id,
            direction: j.direction,
            provider: j.provider,
            source_id: j.source_id,
            source_name: j.source_name,
            target_id: j.target_id,
            state: j.state,
            only_auto: j.only_auto,
            total: j.total,
            matched: j.matched,
            review: j.review,
            not_found: j.not_found,
            written: j.written,
            error: j.error,
            created_at: j.created_at,
            updated_at: j.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct ItemView {
    pub position: i64,
    pub source: RemoteTrack,
    /// `pending`, `auto`, `review`, `chosen`, `not_found`, `skipped`, `written`.
    pub state: String,
    pub candidates: Vec<Candidate>,
    pub chosen_id: Option<String>,
    pub score: Option<f64>,
}

fn item_view(row: ItemRow) -> Option<ItemView> {
    Some(ItemView {
        position: row.position,
        source: serde_json::from_str(&row.source).ok()?,
        state: row.state,
        candidates: row
            .candidates
            .as_deref()
            .and_then(|c| serde_json::from_str(c).ok())
            .unwrap_or_default(),
        chosen_id: row.chosen_id,
        score: row.score,
    })
}

/// Emitted whenever a job advances or changes state.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct SyncJobChanged {
    pub job: JobView,
}

// ----------------------------------------------------------------- helpers

type Res<T> = Result<T, String>;

fn db_err(e: sonora_library::Error) -> String {
    e.to_string()
}

async fn database(app: &AppHandle) -> Res<Arc<Database>> {
    app.state::<AppState>().db().await.map_err(|e| e.message)
}

fn ytm(app: &AppHandle) -> Res<Ytm> {
    app.state::<AppState>()
        .ytm
        .clone()
        .ok_or_else(|| "catalog client unavailable".to_owned())
}

/// The link column for a provider's playlists.
fn service(provider: &str) -> RemoteService {
    if provider.starts_with("spotify") {
        RemoteService::Spotify
    } else {
        RemoteService::YouTube
    }
}

/// Provider name in `sync_matches` (public and API Spotify share track ids).
fn match_key(provider: &str) -> &str {
    if provider == "spotify_public" {
        "spotify"
    } else {
        provider
    }
}

async fn make_provider(app: &AppHandle, key: &str) -> Res<Arc<dyn MusicProvider>> {
    Ok(match key {
        "ytm" => Arc::new(YtmProvider::new(ytm(app)?)),
        "spotify" => Arc::new(crate::spotify_account::provider(app)?),
        "spotify_public" => Arc::new(SpotifyPublic::new(sonora_common::http::client())),
        "youtube" => Arc::new(crate::youtube_account::provider(app).await?),
        other => return Err(format!("unknown provider {other}")),
    })
}

/// A library track built from a YouTube video seen through another API.
fn track_from_youtube(r: &RemoteTrack) -> Track {
    Track {
        video_id: r.id.clone(),
        title: r.title.clone(),
        artists: r
            .artists
            .iter()
            .map(|a| ArtistRef {
                id: None,
                name: a.clone(),
            })
            .collect(),
        album: None,
        duration_ms: r.duration_ms,
        thumbnail: r.thumbnail.clone().map(|url| Thumb {
            url,
            width: None,
            height: None,
        }),
        explicit: false,
        kind: TrackKind::Video,
        year: None,
    }
}

/// Library candidates for a query: songs first, then videos (YouTube Music).
pub(crate) async fn library_candidates(ytm: &Ytm, text: &str) -> Res<Vec<Track>> {
    let mut out = Vec::new();
    for (filter, n) in [(SearchFilter::Songs, 6), (SearchFilter::Videos, 3)] {
        let page = ytm
            .search(text, Some(filter), None)
            .await
            .map_err(|e| e.to_string())?;
        out.extend(
            page.items
                .into_iter()
                .filter_map(|i| match i {
                    ShelfItem::Track(t) => Some(t),
                    _ => None,
                })
                .take(n),
        );
    }
    Ok(out)
}

fn pause_reason(e: &ProviderError) -> Option<String> {
    match e {
        ProviderError::QuotaExceeded => Some("quota".into()),
        ProviderError::RateLimited(s) => Some(format!("rate_limited:{s}")),
        _ => None,
    }
}

async fn emit(app: &AppHandle, db: &Database, id: i64) {
    let job = db.read(|c| sync_store::job(c, id)).ok().flatten();
    if let Some(job) = job
        && let Err(e) = (SyncJobChanged { job: job.into() }).emit(app)
    {
        tracing::debug!("cannot emit sync job: {e}");
    }
}

// ------------------------------------------------------------------ running

/// Jobs being run right now (a job never runs twice at once).
static RUNNING: Mutex<Option<HashSet<i64>>> = Mutex::new(None);

fn claim(id: i64) -> bool {
    let mut guard = RUNNING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.get_or_insert_with(HashSet::new).insert(id)
}

fn release(id: i64) {
    if let Some(set) = RUNNING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
    {
        set.remove(&id);
    }
}

/// Runs a job in the background from wherever it is.
pub fn spawn(app: &AppHandle, id: i64) {
    if !claim(id) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = run(&app, id).await {
            tracing::warn!(job = id, "sync job failed: {e}");
            if let Ok(db) = database(&app).await {
                let _ = db
                    .write(move |c| sync_store::set_job_state(c, id, "failed", Some(&e)))
                    .await;
                emit(&app, &db, id).await;
            }
        }
        release(id);
    });
}

/// Outcome of one phase.
enum Step {
    /// Go on with the next phase.
    Next,
    /// Stop here (review, paused, cancelled or done).
    Stop,
}

async fn run(app: &AppHandle, id: i64) -> Res<()> {
    let db = database(app).await?;
    loop {
        let job = db
            .read(|c| sync_store::job(c, id))
            .map_err(db_err)?
            .ok_or("job not found")?;
        let step = match job.state.as_str() {
            "reading" => read_source(app, &db, &job).await?,
            "matching" => match_items(app, &db, &job).await?,
            "writing" => write_target(app, &db, &job).await?,
            _ => Step::Stop,
        };
        emit(app, &db, id).await;
        if let Step::Stop = step {
            return Ok(());
        }
    }
}

async fn set_state(db: &Database, id: i64, state: &'static str, error: Option<String>) -> Res<()> {
    db.write(move |c| sync_store::set_job_state(c, id, state, error.as_deref()))
        .await
        .map_err(db_err)
}

/// Keeps the phase and notes why the job waits; the retry loop resumes it.
async fn pause(db: &Database, job: &JobRow, reason: String) -> Res<Step> {
    let (id, state) = (job.id, job.state.clone());
    db.write(move |c| sync_store::set_job_state(c, id, &state, Some(&reason)))
        .await
        .map_err(db_err)?;
    Ok(Step::Stop)
}

async fn read_source(app: &AppHandle, db: &Database, job: &JobRow) -> Res<Step> {
    let id = job.id;
    // Items already stored: the reading finished before a restart.
    let have = db.read(|c| sync_store::items(c, id)).map_err(db_err)?.len();
    if have == 0 {
        let sources: Vec<RemoteTrack> = if job.direction == "export" {
            let local = job.source_id.clone();
            db.read(|c| playlists::all_tracks(c, &local))
                .map_err(db_err)?
                .iter()
                .map(RemoteTrack::from_track)
                .collect()
        } else if job.provider == "spotify_public" {
            // The public page also gives the playlist's real name.
            match sonora_sync::spotify_public::fetch(&sonora_common::http::client(), &job.source_id)
                .await
            {
                Ok(p) => {
                    let title = p.playlist.title.clone();
                    db.write(move |c| sync_store::set_job_name(c, id, &title))
                        .await
                        .map_err(db_err)?;
                    p.tracks
                }
                Err(e) => match pause_reason(&e) {
                    Some(r) => return pause(db, job, r).await,
                    None => return Err(e.to_string()),
                },
            }
        } else {
            let provider = make_provider(app, &job.provider).await?;
            match provider.get_playlist_tracks(&job.source_id).await {
                Ok(t) => t,
                Err(e) => match pause_reason(&e) {
                    Some(r) => return pause(db, job, r).await,
                    None => return Err(e.to_string()),
                },
            }
        };
        let json: Vec<String> = sources
            .iter()
            .filter_map(|s| serde_json::to_string(s).ok())
            .collect();
        db.write(move |c| sync_store::add_items(c, id, &json))
            .await
            .map_err(db_err)?;
    }
    set_state(db, id, "matching", None).await?;
    Ok(Step::Next)
}

/// Result of matching one track.
struct Matched {
    state: &'static str,
    candidates: Vec<Candidate>,
    chosen: Option<String>,
    score: Option<f64>,
}

fn from_decision(decision: Decision, candidates: Vec<Candidate>) -> Matched {
    let pick = |r: &Ranked| candidates.get(r.index).cloned();
    match decision {
        Decision::Auto(r) => {
            let c = pick(&r);
            Matched {
                state: "auto",
                chosen: c.as_ref().map(|c| c.id.clone()),
                candidates: c.into_iter().collect(),
                score: Some(r.score),
            }
        }
        Decision::Review(top) | Decision::NotFound(top) if top.is_empty() => Matched {
            state: "not_found",
            candidates: Vec::new(),
            chosen: None,
            score: None,
        },
        Decision::Review(top) => Matched {
            state: "review",
            score: top.first().map(|r| r.score),
            candidates: top
                .iter()
                .filter_map(|r| {
                    pick(r).map(|c| Candidate {
                        score: r.score,
                        ..c
                    })
                })
                .collect(),
            chosen: None,
        },
        Decision::NotFound(top) => Matched {
            state: "not_found",
            score: top.first().map(|r| r.score),
            candidates: top
                .iter()
                .filter_map(|r| {
                    pick(r).map(|c| Candidate {
                        score: r.score,
                        ..c
                    })
                })
                .collect(),
            chosen: None,
        },
    }
}

/// Matches one source track against the target.
async fn match_one(
    app: &AppHandle,
    db: &Database,
    job: &JobRow,
    target: Option<&Arc<dyn MusicProvider>>,
    source: &RemoteTrack,
) -> Result<Matched, ProviderError> {
    let other = |e: String| ProviderError::Other(e);
    let (source_key, target_key) = if job.direction == "import" {
        (match_key(&job.provider).to_owned(), LIBRARY.to_owned())
    } else {
        (LOCAL_PROVIDER.to_owned(), job.provider.clone())
    };
    // 1. A decision taken before.
    let (sk, tk, sid) = (source_key.clone(), target_key.clone(), source.id.clone());
    if let Some(saved) = db
        .read(move |c| sync_store::find_match(c, &sk, &sid, &tk))
        .map_err(|e| other(e.to_string()))?
    {
        let Some(target_id) = saved.target_id else {
            return Ok(Matched {
                state: "skipped",
                candidates: Vec::new(),
                chosen: None,
                score: None,
            });
        };
        let state = if saved.manual { "chosen" } else { "auto" };
        let candidate = if job.direction == "import" {
            let tid = target_id.clone();
            db.read(move |c| sonora_library::tracks::get(c, &tid))
                .ok()
                .flatten()
                .map(|t| Candidate::from_track(&t, saved.score.unwrap_or(1.0)))
        } else {
            Some(Candidate {
                id: target_id.clone(),
                title: source.title.clone(),
                artists: source.artists.clone(),
                album: source.album.clone(),
                duration_ms: source.duration_ms,
                thumbnail: None,
                video: false,
                score: saved.score.unwrap_or(1.0),
                track: None,
            })
        };
        if let Some(c) = candidate {
            return Ok(Matched {
                state,
                chosen: Some(c.id.clone()),
                score: saved.score,
                candidates: vec![c],
            });
        }
    }
    // 2. The same YouTube id on both sides: nothing to search.
    let youtube = |p: &str| p == "ytm" || p == "youtube";
    if job.direction == "export" && youtube(&job.provider) {
        // Files from the user's disk have no YouTube id.
        if source.id.starts_with("local:") {
            return Ok(Matched {
                state: "not_found",
                candidates: Vec::new(),
                chosen: None,
                score: None,
            });
        }
        return Ok(Matched {
            state: "auto",
            chosen: Some(source.id.clone()),
            candidates: vec![Candidate::from_remote(source, 1.0)],
            score: Some(1.0),
        });
    }
    if job.direction == "import" && youtube(&job.provider) {
        let track = track_from_youtube(source);
        return Ok(Matched {
            state: "auto",
            chosen: Some(track.video_id.clone()),
            candidates: vec![Candidate::from_track(&track, 1.0)],
            score: Some(1.0),
        });
    }
    // 3. Search and score.
    let song = Song::from(source);
    let query = matcher::query_for(&song, source.isrc.as_deref());
    let (songs, candidates): (Vec<Song>, Vec<Candidate>) = if job.direction == "import" {
        let ytm = ytm(app).map_err(other)?;
        let found = library_candidates(&ytm, &matcher::search_text(&query))
            .await
            .map_err(other)?;
        found
            .iter()
            .map(|t| (Song::from(t), Candidate::from_track(t, 0.0)))
            .unzip()
    } else {
        let target = target.ok_or_else(|| other("no target provider".into()))?;
        let found = target.search_tracks(&query, 8).await?;
        found
            .iter()
            .map(|r| (Song::from(r), Candidate::from_remote(r, 0.0)))
            .unzip()
    };
    let ranked = matcher::rank(&song, &songs);
    let matched = from_decision(matcher::decide(&ranked), candidates);
    // Automatic decisions are remembered too (a manual one always wins).
    if matched.state == "auto" {
        let decision = StoredMatch {
            target_id: matched.chosen.clone(),
            score: matched.score,
            manual: false,
        };
        let sid = source.id.clone();
        let _ = db
            .write(move |c| sync_store::save_match(c, &source_key, &sid, &target_key, &decision))
            .await;
    }
    Ok(matched)
}

async fn match_items(app: &AppHandle, db: &Database, job: &JobRow) -> Res<Step> {
    let id = job.id;
    let pending: Vec<(i64, RemoteTrack)> = db
        .read(|c| sync_store::items(c, id))
        .map_err(db_err)?
        .into_iter()
        .filter(|r| r.state == "pending")
        .filter_map(|r| Some((r.position, serde_json::from_str(&r.source).ok()?)))
        .collect();
    let target = if job.direction == "export" {
        Some(make_provider(app, &job.provider).await?)
    } else {
        None
    };
    let mut done = 0usize;
    for chunk in pending.chunks(PARALLEL) {
        // Stop early when the user cancelled.
        let state = db
            .read(|c| sync_store::job(c, id))
            .map_err(db_err)?
            .map(|j| j.state);
        if state.as_deref() != Some("matching") {
            return Ok(Step::Stop);
        }
        let results = join_all(
            chunk
                .iter()
                .map(|(pos, src)| {
                    let target = target.clone();
                    Box::pin(
                        async move { (*pos, match_one(app, db, job, target.as_ref(), src).await) },
                    )
                })
                .collect(),
        )
        .await;
        for (pos, result) in results {
            let m = match result {
                Ok(m) => m,
                Err(e) => match pause_reason(&e) {
                    Some(r) => return pause(db, job, r).await,
                    None => {
                        tracing::debug!(job = id, pos, "match failed: {e}");
                        Matched {
                            state: "not_found",
                            candidates: Vec::new(),
                            chosen: None,
                            score: None,
                        }
                    }
                },
            };
            let candidates = serde_json::to_string(&m.candidates).ok();
            db.write(move |c| {
                sync_store::set_item(
                    c,
                    id,
                    pos,
                    m.state,
                    candidates.as_deref(),
                    m.chosen.as_deref(),
                    m.score,
                )
            })
            .await
            .map_err(db_err)?;
        }
        done += chunk.len();
        if done.is_multiple_of(PARALLEL * 4) {
            db.write(move |c| sync_store::refresh_job_counts(c, id))
                .await
                .map_err(db_err)?;
            emit(app, db, id).await;
        }
    }
    db.write(move |c| sync_store::refresh_job_counts(c, id))
        .await
        .map_err(db_err)?;
    let job = db
        .read(|c| sync_store::job(c, id))
        .map_err(db_err)?
        .ok_or("job not found")?;
    let next = if job.review > 0 && !job.only_auto {
        "review"
    } else {
        "writing"
    };
    set_state(db, id, next, None).await?;
    Ok(if next == "review" {
        Step::Stop
    } else {
        Step::Next
    })
}

/// Minimal `join_all` over boxed futures (polls them concurrently).
async fn join_all<F: std::future::Future + Unpin>(mut futures: Vec<F>) -> Vec<F::Output> {
    use std::future::poll_fn;
    use std::task::Poll;
    let mut results: Vec<Option<F::Output>> = futures.iter().map(|_| None).collect();
    poll_fn(|cx| {
        let mut all = true;
        for (f, slot) in futures.iter_mut().zip(results.iter_mut()) {
            if slot.is_none() {
                match std::pin::Pin::new(f).poll(cx) {
                    Poll::Ready(v) => *slot = Some(v),
                    Poll::Pending => all = false,
                }
            }
        }
        if all { Poll::Ready(()) } else { Poll::Pending }
    })
    .await;
    results.into_iter().flatten().collect()
}

/// Items ready to be written: automatic or chosen matches not written yet.
fn chosen_items(items: &[ItemRow]) -> Vec<(i64, String, Option<Track>)> {
    items
        .iter()
        .filter(|r| r.state == "auto" || r.state == "chosen")
        .filter_map(|r| {
            let chosen = r.chosen_id.clone()?;
            let track = r
                .candidates
                .as_deref()
                .and_then(|c| serde_json::from_str::<Vec<Candidate>>(c).ok())
                .and_then(|cs| cs.into_iter().find(|c| c.id == chosen))
                .and_then(|c| c.track);
            Some((r.position, chosen, track))
        })
        .collect()
}

async fn mark_written(db: &Database, id: i64, positions: Vec<i64>) -> Res<()> {
    db.write(move |c| {
        for p in positions {
            c.prepare_cached(
                "UPDATE sync_job_items SET state = 'written' WHERE job_id = ?1 AND position = ?2",
            )?
            .execute((id, p))?;
        }
        sync_store::refresh_job_counts(c, id)
    })
    .await
    .map_err(db_err)
}

async fn write_target(app: &AppHandle, db: &Database, job: &JobRow) -> Res<Step> {
    let id = job.id;
    let items = db.read(|c| sync_store::items(c, id)).map_err(db_err)?;
    let ready = chosen_items(&items);
    let svc = service(&job.provider);
    if job.direction == "import" {
        // The linked playlist (resync) or a new one.
        let local = match &job.target_id {
            Some(t) => t.clone(),
            None => {
                let (remote, name) = (job.source_id.clone(), job.source_name.clone());
                let local = db
                    .write(move |c| {
                        if let Some(l) = playlists::find_linked(c, svc, &remote)? {
                            return Ok(l);
                        }
                        let l = playlists::create(c, &name, None)?;
                        playlists::set_remote_id(c, &l, svc, &remote)?;
                        Ok(l)
                    })
                    .await
                    .map_err(db_err)?;
                let l = local.clone();
                db.write(move |c| sync_store::set_job_target(c, id, &l))
                    .await
                    .map_err(db_err)?;
                local
            }
        };
        let (positions, tracks): (Vec<i64>, Vec<Track>) = ready
            .into_iter()
            .filter_map(|(p, _, t)| Some((p, t?)))
            .unzip();
        let l = local.clone();
        db.write(move |c| {
            let have = playlists::track_ids(c, &l)?;
            let mut seen = HashSet::new();
            let new: Vec<Track> = tracks
                .into_iter()
                .filter(|t| !have.contains(&t.video_id) && seen.insert(t.video_id.clone()))
                .collect();
            playlists::add_items(c, &l, &new, None).map(drop)
        })
        .await
        .map_err(db_err)?;
        mark_written(db, id, positions).await?;
        for scope in [LibraryScope::Playlists, LibraryScope::PlaylistItems] {
            let _ = LibraryChanged {
                scope,
                playlist_id: Some(local.clone()),
            }
            .emit(app);
        }
    } else {
        let provider = make_provider(app, &job.provider).await?;
        // The playlist already there (resync) or a new one.
        let (target, existing) = match &job.target_id {
            Some(t) => (t.clone(), HashSet::new()),
            None => {
                let local = job.source_id.clone();
                let linked = db
                    .read(|c| playlists::remote_id(c, &local, svc))
                    .map_err(db_err)?;
                match linked {
                    Some(remote) => {
                        let have: HashSet<String> =
                            match provider.get_playlist_tracks(&remote).await {
                                Ok(t) => t.into_iter().map(|t| t.id).collect(),
                                Err(e) => match pause_reason(&e) {
                                    Some(r) => return pause(db, job, r).await,
                                    None => return Err(e.to_string()),
                                },
                            };
                        (remote, have)
                    }
                    None => {
                        let created = provider
                            .create_playlist(&job.source_name, "Exportada desde Sonora", false)
                            .await;
                        let remote = match created {
                            Ok(r) => r,
                            Err(e) => match pause_reason(&e) {
                                Some(r) => return pause(db, job, r).await,
                                None => return Err(e.to_string()),
                            },
                        };
                        let (l, r) = (local.clone(), remote.clone());
                        db.write(move |c| playlists::set_remote_id(c, &l, svc, &r))
                            .await
                            .map_err(db_err)?;
                        (remote, HashSet::new())
                    }
                }
            }
        };
        let t = target.clone();
        db.write(move |c| sync_store::set_job_target(c, id, &t))
            .await
            .map_err(db_err)?;
        let mut seen = existing;
        let (already, todo): (Vec<_>, Vec<_>) = ready
            .into_iter()
            .partition(|(_, chosen, _)| !seen.insert(chosen.clone()));
        mark_written(db, id, already.into_iter().map(|(p, _, _)| p).collect()).await?;
        for chunk in todo.chunks(WRITE_CHUNK) {
            let ids: Vec<String> = chunk.iter().map(|(_, c, _)| c.clone()).collect();
            if let Err(e) = provider.add_tracks(&target, &ids).await {
                return match pause_reason(&e) {
                    Some(r) => pause(db, job, r).await,
                    None => Err(e.to_string()),
                };
            }
            mark_written(db, id, chunk.iter().map(|(p, _, _)| *p).collect()).await?;
            emit(app, db, id).await;
        }
    }
    set_state(db, id, "done", None).await?;
    Ok(Step::Stop)
}

// ------------------------------------------------------------------- public

pub async fn providers(app: &AppHandle) -> Vec<ProviderStatus> {
    let state = app.state::<AppState>();
    let accounts = state
        .settings
        .lock()
        .map(|s| s.accounts.clone())
        .unwrap_or_default();
    let ytm_session = state.ytm.as_ref().is_some_and(|y| y.client().has_session());
    let status = |key: &str, connected: bool, can_list: bool, can_write: bool| ProviderStatus {
        key: key.into(),
        connected,
        can_list,
        can_write,
    };
    vec![
        status("ytm", ytm_session, true, true),
        status("spotify", accounts.spotify_user.is_some(), true, true),
        status("spotify_public", true, false, false),
        status("youtube", accounts.youtube_connected, true, true),
    ]
}

pub async fn remote_playlists(app: &AppHandle, provider: &str) -> Res<Vec<RemotePlaylist>> {
    make_provider(app, provider)
        .await?
        .list_playlists()
        .await
        .map_err(|e| e.to_string())
}

/// Starts an import (`source` = remote playlist id or link) or an export
/// (`source` = local playlist id). Returns the job id.
pub async fn start(
    app: &AppHandle,
    direction: &str,
    provider: &str,
    source: &str,
    name: &str,
    only_auto: bool,
) -> Res<i64> {
    if direction != "import" && direction != "export" {
        return Err(format!("unknown direction {direction}"));
    }
    if direction == "export" && provider == "spotify_public" {
        return Err("public Spotify playlists are read-only".into());
    }
    // A pasted link becomes the playlist id, so the same playlist shared with
    // another `?si=` still links to the same local copy.
    let source = if provider == "spotify_public" {
        sonora_sync::spotify_public::playlist_id(source)
            .ok_or_else(|| "not a Spotify playlist link".to_owned())?
    } else {
        source.trim().to_owned()
    };
    let db = database(app).await?;
    let (d, p, s, n) = (
        direction.to_owned(),
        provider.to_owned(),
        source,
        name.trim().to_owned(),
    );
    let id = db
        .write(move |c| sync_store::create_job(c, &d, &p, &s, &n, only_auto))
        .await
        .map_err(db_err)?;
    emit(app, &db, id).await;
    spawn(app, id);
    Ok(id)
}

pub async fn jobs(app: &AppHandle) -> Res<Vec<JobView>> {
    let db = database(app).await?;
    Ok(db
        .read(|c| sync_store::jobs(c, 50))
        .map_err(db_err)?
        .into_iter()
        .map(JobView::from)
        .collect())
}

pub async fn items(app: &AppHandle, id: i64) -> Res<Vec<ItemView>> {
    let db = database(app).await?;
    Ok(db
        .read(|c| sync_store::items(c, id))
        .map_err(db_err)?
        .into_iter()
        .filter_map(item_view)
        .collect())
}

/// The user's pick for a doubtful or missing track (`None`: skip it). Kept
/// for later syncs.
pub async fn choose(app: &AppHandle, id: i64, position: i64, candidate: Option<String>) -> Res<()> {
    let db = database(app).await?;
    let job = db
        .read(|c| sync_store::job(c, id))
        .map_err(db_err)?
        .ok_or("job not found")?;
    let row = db
        .read(|c| sync_store::items(c, id))
        .map_err(db_err)?
        .into_iter()
        .find(|r| r.position == position)
        .ok_or("item not found")?;
    let source: RemoteTrack = serde_json::from_str(&row.source).map_err(|e| e.to_string())?;
    let (source_key, target_key) = if job.direction == "import" {
        (match_key(&job.provider).to_owned(), LIBRARY.to_owned())
    } else {
        (LOCAL_PROVIDER.to_owned(), job.provider.clone())
    };
    let state = if candidate.is_some() {
        "chosen"
    } else {
        "skipped"
    };
    let decision = StoredMatch {
        target_id: candidate.clone(),
        score: None,
        manual: true,
    };
    db.write(move |c| {
        sync_store::set_item(c, id, position, state, None, candidate.as_deref(), None)?;
        sync_store::save_match(c, &source_key, &source.id, &target_key, &decision)?;
        sync_store::refresh_job_counts(c, id)
    })
    .await
    .map_err(db_err)?;
    emit(app, &db, id).await;
    Ok(())
}

/// A manual search for one item; the results replace its candidates.
pub async fn search(app: &AppHandle, id: i64, position: i64, text: &str) -> Res<Vec<Candidate>> {
    let db = database(app).await?;
    let job = db
        .read(|c| sync_store::job(c, id))
        .map_err(db_err)?
        .ok_or("job not found")?;
    let row = db
        .read(|c| sync_store::items(c, id))
        .map_err(db_err)?
        .into_iter()
        .find(|r| r.position == position)
        .ok_or("item not found")?;
    let source: RemoteTrack = serde_json::from_str(&row.source).map_err(|e| e.to_string())?;
    let song = Song::from(&source);
    let mut candidates: Vec<Candidate> = if job.direction == "import" {
        library_candidates(&ytm(app)?, text)
            .await?
            .iter()
            .map(|t| Candidate::from_track(t, matcher::score_songs(&song, &Song::from(t))))
            .collect()
    } else {
        let query = TrackQuery {
            title: text.to_owned(),
            artists: Vec::new(),
            album: None,
            duration_ms: None,
            isrc: None,
        };
        make_provider(app, &job.provider)
            .await?
            .search_tracks(&query, 8)
            .await
            .map_err(|e| e.to_string())?
            .iter()
            .map(|r| Candidate::from_remote(r, matcher::score_songs(&song, &Song::from(r))))
            .collect()
    };
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    let json = serde_json::to_string(&candidates).map_err(|e| e.to_string())?;
    db.write(move |c| {
        c.prepare_cached(
            "UPDATE sync_job_items SET candidates = ?3 WHERE job_id = ?1 AND position = ?2",
        )?
        .execute((id, position, &json))?;
        Ok(())
    })
    .await
    .map_err(db_err)?;
    Ok(candidates)
}

/// Leaves the review and writes what was matched or chosen.
pub async fn resume(app: &AppHandle, id: i64) -> Res<()> {
    let db = database(app).await?;
    let job = db
        .read(|c| sync_store::job(c, id))
        .map_err(db_err)?
        .ok_or("job not found")?;
    match job.state.as_str() {
        "review" => {
            db.write(move |c| sync_store::skip_unreviewed(c, id))
                .await
                .map_err(db_err)?;
            set_state(&db, id, "writing", None).await?;
        }
        "reading" | "matching" | "writing" => {
            let state: &'static str = match job.state.as_str() {
                "reading" => "reading",
                "matching" => "matching",
                _ => "writing",
            };
            set_state(&db, id, state, None).await?;
        }
        _ => return Ok(()),
    }
    spawn(app, id);
    Ok(())
}

pub async fn cancel(app: &AppHandle, id: i64) -> Res<()> {
    let db = database(app).await?;
    set_state(&db, id, "cancelled", None).await?;
    emit(app, &db, id).await;
    Ok(())
}

/// CSV report of a job (source track, result, chosen match, score).
pub async fn report_csv(app: &AppHandle, id: i64) -> Res<String> {
    let rows = items(app, id).await?;
    let mut out =
        String::from("\u{feff}position,title,artists,result,match_title,match_artists,score\n");
    let field = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    for r in rows {
        let chosen = r
            .chosen_id
            .as_ref()
            .and_then(|id| r.candidates.iter().find(|c| &c.id == id));
        out.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            r.position + 1,
            field(&r.source.title),
            field(&r.source.artists.join(", ")),
            r.state,
            field(chosen.map(|c| c.title.as_str()).unwrap_or("")),
            field(&chosen.map(|c| c.artists.join(", ")).unwrap_or_default()),
            r.score.map(|s| format!("{s:.2}")).unwrap_or_default(),
        ));
    }
    Ok(out)
}

/// At startup: resumes the jobs that were running, then retries paused ones
/// every 15 minutes (quota back after midnight Pacific, rate limits over).
pub fn start_background(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            if let Ok(db) = database(&app).await
                && let Ok(list) = db.read(sync_store::unfinished_jobs)
            {
                for job in list {
                    if matches!(job.state.as_str(), "reading" | "matching" | "writing") {
                        spawn(&app, job.id);
                    }
                }
            }
            tokio::time::sleep(RETRY_EVERY).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(position: i64, state: &str, chosen: Option<&str>, candidates: &[Candidate]) -> ItemRow {
        ItemRow {
            position,
            source: "{}".into(),
            state: state.into(),
            candidates: Some(serde_json::to_string(candidates).unwrap()),
            chosen_id: chosen.map(str::to_owned),
            score: None,
        }
    }

    fn candidate(id: &str, with_track: bool) -> Candidate {
        let track = with_track.then(|| Track {
            video_id: id.into(),
            title: "T".into(),
            artists: Vec::new(),
            album: None,
            duration_ms: None,
            thumbnail: None,
            explicit: false,
            kind: TrackKind::Song,
            year: None,
        });
        Candidate {
            id: id.into(),
            title: "T".into(),
            artists: Vec::new(),
            album: None,
            duration_ms: None,
            thumbnail: None,
            video: false,
            score: 1.0,
            track,
        }
    }

    #[test]
    fn only_matched_or_chosen_items_are_written() {
        let rows = [
            item(0, "auto", Some("a"), &[candidate("a", true)]),
            item(1, "review", None, &[candidate("b", true)]),
            item(
                2,
                "chosen",
                Some("c2"),
                &[candidate("c1", true), candidate("c2", true)],
            ),
            item(3, "not_found", None, &[]),
            item(4, "written", Some("e"), &[candidate("e", true)]),
            item(5, "chosen", Some("f"), &[candidate("f", false)]),
        ];
        let ready = chosen_items(&rows);
        let summary: Vec<_> = ready
            .iter()
            .map(|(p, id, t)| (*p, id.as_str(), t.as_ref().map(|t| t.video_id.as_str())))
            .collect();
        assert_eq!(
            summary,
            [(0, "a", Some("a")), (2, "c2", Some("c2")), (5, "f", None)]
        );
    }

    #[test]
    fn decisions_become_item_states() {
        let cands = vec![
            candidate("x", false),
            candidate("y", false),
            candidate("z", false),
        ];
        let auto = from_decision(
            Decision::Auto(Ranked {
                index: 1,
                score: 0.95,
            }),
            cands.clone(),
        );
        assert_eq!((auto.state, auto.chosen.as_deref()), ("auto", Some("y")));
        assert_eq!(auto.candidates.len(), 1);

        let review = from_decision(
            Decision::Review(vec![
                Ranked {
                    index: 2,
                    score: 0.8,
                },
                Ranked {
                    index: 0,
                    score: 0.6,
                },
            ]),
            cands.clone(),
        );
        assert_eq!(review.state, "review");
        assert_eq!(review.candidates[0].id, "z");
        assert!((review.candidates[0].score - 0.8).abs() < 1e-9);

        let none = from_decision(Decision::NotFound(Vec::new()), cands);
        assert_eq!(none.state, "not_found");
    }

    #[test]
    fn provider_keys_map_to_links_and_matches() {
        assert_eq!(service("spotify_public"), RemoteService::Spotify);
        assert_eq!(service("youtube"), RemoteService::YouTube);
        assert_eq!(match_key("spotify_public"), "spotify");
        assert_eq!(match_key("ytm"), "ytm");
    }
}
