//! The listener's taste (T5.9): genres of their artists from MusicBrainz
//! (fetched in the background, one request per second), and the "For you"
//! shelves built from it, so Explore and Home follow what the person
//! listens to instead of their country's charts.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use sonora_common::cache::unix_now;
use sonora_common::{ArtistSummary, ShelfItem, Track, WatchSeed};
use sonora_integrations::metadata::MetadataClient;
use sonora_library::playlists::{self, PlaylistInfo};
use sonora_library::taste::{self, ArtistTaste};
use specta::Type;
use tauri::{AppHandle, Manager};

use crate::error::{AppError, AppResult, ErrorCode};
use crate::state::AppState;

/// Artists whose genres are looked up (by affinity).
const TAGGED_ARTISTS: usize = 80;
/// Genres are refreshed after this long.
const TAGS_MAX_AGE_S: i64 = 120 * 24 * 3600;
const TAGS_EVERY: Duration = Duration::from_secs(12 * 3600);
const STARTUP_DELAY: Duration = Duration::from_secs(90);
/// "For you" is rebuilt at most this often (it costs catalog requests).
const FOR_YOU_TTL: Duration = Duration::from_secs(3 * 3600);
const BECAUSE_SHELVES: usize = 3;
const SIMILAR_SHELVES: usize = 2;
const SHELF_SIZE: usize = 15;
/// Shelves of catalog playlists, one per main genre.
const GENRE_SHELVES: usize = 3;

#[derive(Debug, Clone, Serialize, Type)]
pub struct GenreWeight {
    /// Stable id (`rock`, `hiphop`, `reggaeton`...): the UI names it.
    pub genre: String,
    pub weight: f64,
}

/// One "For you" shelf. `kind`: `because` (songs like `subject`'s),
/// `similar` (artists like `subject`), `spotify` (the base platform's own
/// mixes), `mixes` (Sonora's genre, decade and artist mixes) or `genre`
/// (catalog playlists of the listener's genre `subject`).
#[derive(Debug, Clone, Serialize, Type)]
pub struct ForYouShelf {
    pub kind: String,
    pub subject: String,
    pub tracks: Vec<Track>,
    pub artists: Vec<ArtistSummary>,
    pub playlists: Vec<PlaylistInfo>,
    /// Catalog items (playlists of a genre).
    pub catalog: Vec<ShelfItem>,
}

#[derive(Default)]
pub struct ForYouCache(Mutex<Option<(Instant, Vec<ForYouShelf>)>>);

/// Fetches missing genres in the background, now and then.
pub fn start(app: &AppHandle) {
    app.manage(ForYouCache::default());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(STARTUP_DELAY).await;
        loop {
            #[cfg(desktop)]
            match fetch_spotify_top(&app).await {
                Ok(n) if n > 0 => tracing::info!(artists = n, "Spotify's most played fetched"),
                Ok(_) => {}
                Err(e) => tracing::debug!("Spotify's most played: {e}"),
            }
            match fetch_similar(&app).await {
                Ok(n) if n > 0 => tracing::info!(artists = n, "similar artists fetched (Last.fm)"),
                Ok(_) => {}
                Err(e) => tracing::debug!("similar artists: {e}"),
            }
            match pull_external(&app).await {
                Ok(true) => tracing::info!("Spotify taste taken from the account"),
                Ok(false) => {}
                Err(e) => tracing::debug!("Spotify taste from the account: {e}"),
            }
            match fetch_tags(&app).await {
                Ok(n) if n > 0 => tracing::info!(artists = n, "artist genres fetched"),
                Ok(_) => {}
                Err(e) => tracing::debug!("artist genres: {e}"),
            }
            tokio::time::sleep(TAGS_EVERY).await;
        }
    });
}

/// Spotify's "most played" (this month, half a year, all time), refetched
/// after this long: the taste, the DJ and the mixes then know what the
/// listener plays outside Sonora.
#[cfg(desktop)]
const SPOTIFY_TOP_MAX_AGE_S: i64 = 24 * 3600;
/// Weight of the first artist of each range (the rest decrease from it):
/// this month counts most; a like weighs 0.5.
#[cfg(desktop)]
const SPOTIFY_RANGES: [(&str, f64); 3] =
    [("SHORT_TERM", 8.0), ("MID_TERM", 5.0), ("LONG_TERM", 3.0)];
#[cfg(desktop)]
const SPOTIFY_TOP: usize = 50;

#[cfg(desktop)]
async fn fetch_spotify_top(app: &AppHandle) -> Result<usize, String> {
    let state = app.state::<AppState>();
    let connected = state
        .settings
        .lock()
        .is_ok_and(|s| s.accounts.spotify_web && !s.storage.offline_mode);
    if !connected {
        return Ok(0);
    }
    let db = state.db().await.map_err(|e| e.message)?;
    let now = unix_now();
    let old = db.read(taste::external).map_err(|e| e.to_string())?;
    if now - old.fetched_at < SPOTIFY_TOP_MAX_AGE_S {
        return Ok(0);
    }
    let spotify = crate::spotify_account::provider(app)?;
    // By lowercase name: (name as shown, weight).
    let mut weights: std::collections::HashMap<String, (String, f64)> =
        std::collections::HashMap::new();
    let mut add = |name: &str, w: f64| {
        let e = weights
            .entry(name.to_lowercase())
            .or_insert_with(|| (name.to_owned(), 0.0));
        e.1 += w;
    };
    for (range, top) in SPOTIFY_RANGES {
        let (artists, tracks) = spotify
            .top_content(range, SPOTIFY_TOP)
            .await
            .map_err(|e| e.to_string())?;
        let n = artists.len().max(1) as f64;
        for (i, a) in artists.iter().enumerate() {
            add(&a.name, top * (1.0 - i as f64 / n));
        }
        // The artists of the most played songs count a little too.
        let n = tracks.len().max(1) as f64;
        for (i, t) in tracks.iter().enumerate() {
            if let Some(a) = t.artists.first() {
                add(a, top * 0.25 * (1.0 - i as f64 / n));
            }
        }
    }
    let mut artists: Vec<(String, f64)> = weights.into_values().collect();
    artists.sort_by(|a, b| b.1.total_cmp(&a.1));
    let count = artists.len();
    let fetched = taste::ExternalTaste {
        fetched_at: now,
        artists,
    };
    push_external(app, &fetched).await;
    db.write(move |c| taste::save_external(c, &fetched))
        .await
        .map_err(|e| e.to_string())?;
    if let Some(cache) = app.try_state::<ForYouCache>()
        && let Ok(mut c) = cache.0.lock()
    {
        // "For you" follows the new taste on its next visit.
        *c = None;
    }
    Ok(count)
}

/// Puts Spotify's most played in the account's cloud settings (only this
/// account can read them): the phone, which has no Spotify session, gets
/// the same taste.
#[cfg(desktop)]
async fn push_external(app: &AppHandle, value: &taste::ExternalTaste) {
    let Ok(cloud) = crate::cloud_account::cloud(app) else {
        return;
    };
    let Some(me) = cloud.user_id() else { return };
    let row = serde_json::json!({ "user_id": me, "data": { "external_taste": value } });
    if let Err(e) = cloud.upsert("user_settings", &row, "user_id").await {
        tracing::debug!("taste not shared with the account's devices: {e}");
    }
}

/// Takes the account's Spotify taste from the cloud when it's newer than
/// the one here (devices without a Spotify session).
async fn pull_external(app: &AppHandle) -> Result<bool, String> {
    #[derive(serde::Deserialize)]
    struct Row {
        data: serde_json::Value,
    }
    let state = app.state::<AppState>();
    if state.settings.lock().is_ok_and(|s| s.accounts.spotify_web) {
        return Ok(false);
    }
    let cloud = crate::cloud_account::cloud(app).map_err(|e| e.message)?;
    let Some(me) = cloud.user_id() else {
        return Ok(false);
    };
    let rows: Vec<Row> = cloud
        .select(
            "user_settings",
            &format!("select=data&user_id={}", sonora_cloud::eq(&me)),
        )
        .await
        .map_err(|e| e.to_string())?;
    let Some(remote) = rows.into_iter().next().and_then(|r| {
        serde_json::from_value::<taste::ExternalTaste>(r.data["external_taste"].clone()).ok()
    }) else {
        return Ok(false);
    };
    let db = state.db().await.map_err(|e| e.message)?;
    let here = db.read(taste::external).map_err(|e| e.to_string())?;
    if remote.fetched_at <= here.fetched_at {
        return Ok(false);
    }
    db.write(move |c| taste::save_external(c, &remote))
        .await
        .map_err(|e| e.to_string())?;
    if let Some(cache) = app.try_state::<ForYouCache>()
        && let Ok(mut c) = cache.0.lock()
    {
        *c = None;
    }
    Ok(true)
}

/// Last.fm's similar artists (what everyone listens to) are refetched after
/// this long, for this many of the listener's top artists.
const SIMILAR_MAX_AGE_S: i64 = 7 * 24 * 3600;
const SIMILAR_SEEDS: usize = 15;
const SIMILAR_PER_ARTIST: usize = 30;

/// Artists similar to the listener's top ones, from Last.fm (free, with the
/// API key set for scrobbling): recommendations keep to that neighbourhood.
async fn fetch_similar(app: &AppHandle) -> Result<usize, String> {
    #[derive(serde::Deserialize)]
    struct Answer {
        similarartists: Option<List>,
    }
    #[derive(serde::Deserialize)]
    struct List {
        #[serde(default)]
        artist: Vec<Named>,
    }
    #[derive(serde::Deserialize)]
    struct Named {
        name: String,
    }
    let state = app.state::<AppState>();
    let key = state
        .settings
        .lock()
        .map(|s| s.accounts.lastfm_api_key.trim().to_owned())
        .unwrap_or_default();
    if key.is_empty() || state.settings.lock().is_ok_and(|s| s.storage.offline_mode) {
        return Ok(0);
    }
    let db = state.db().await.map_err(|e| e.message)?;
    let now = unix_now();
    let old = db
        .read(sonora_library::fit::similar)
        .map_err(|e| e.to_string())?;
    if now - old.fetched_at < SIMILAR_MAX_AGE_S {
        return Ok(0);
    }
    let top: Vec<String> = db
        .read(move |c| taste::artist_affinity(c, now))
        .map_err(|e| e.to_string())?
        .into_iter()
        .take(SIMILAR_SEEDS)
        .map(|a| a.name)
        .collect();
    let http = sonora_common::http::client();
    let mut found: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for name in &top {
        let url = reqwest::Url::parse_with_params(
            "https://ws.audioscrobbler.com/2.0/",
            &[
                ("method", "artist.getsimilar"),
                ("artist", name.as_str()),
                ("api_key", key.as_str()),
                ("format", "json"),
                ("limit", &SIMILAR_PER_ARTIST.to_string()),
            ],
        )
        .map_err(|e| e.to_string())?;
        let Ok(res) = http.get(url).send().await else {
            continue;
        };
        if let Ok(answer) = res.json::<Answer>().await {
            found.extend(
                answer
                    .similarartists
                    .map(|l| l.artist)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|a| a.name.to_lowercase()),
            );
        }
        // Gentle with the free API.
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let count = found.len();
    if count == 0 {
        return Ok(0);
    }
    let similar = sonora_library::fit::Similar {
        fetched_at: now,
        artists: found.into_iter().collect(),
    };
    db.write(move |c| sonora_library::fit::save_similar(c, &similar))
        .await
        .map_err(|e| e.to_string())?;
    Ok(count)
}

async fn fetch_tags(app: &AppHandle) -> Result<usize, String> {
    let state = app.state::<AppState>();
    if state.settings.lock().is_ok_and(|s| s.storage.offline_mode) {
        return Ok(0);
    }
    let db = state.db().await.map_err(|e| e.message)?;
    let now = unix_now();
    let artists: Vec<ArtistTaste> = db
        .read(move |c| taste::artist_affinity(c, now))
        .map_err(|e| e.to_string())?
        .into_iter()
        .take(TAGGED_ARTISTS)
        .collect();
    let ids: Vec<String> = artists.iter().map(|a| a.id.clone()).collect();
    let due: HashSet<String> = db
        .read(move |c| taste::tags_due(c, &ids, now, TAGS_MAX_AGE_S))
        .map_err(|e| e.to_string())?
        .into_iter()
        .collect();
    if due.is_empty() {
        return Ok(0);
    }
    let client = MetadataClient::new().map_err(|e| e.to_string())?;
    let mut n = 0;
    for a in artists.iter().filter(|a| due.contains(&a.id)) {
        // A failed lookup is retried next time; "no tags" is stored as [].
        let Ok(tags) = client.artist_tags(&a.name).await else {
            continue;
        };
        let (id, name) = (a.id.clone(), a.name.clone());
        db.write(move |c| taste::save_tags(c, &id, &name, &tags, unix_now()))
            .await
            .map_err(|e| e.to_string())?;
        n += 1;
    }
    Ok(n)
}

/// Genres the listener plays, heaviest first (empty until genres arrive).
pub async fn genres(app: &AppHandle) -> AppResult<Vec<GenreWeight>> {
    let db = app.state::<AppState>().db().await?;
    let now = unix_now();
    let (artists, tags) =
        db.read(move |c| Ok((taste::artist_affinity(c, now)?, taste::all_tags(c)?)))?;
    Ok(taste::genre_weights(&artists, &tags)
        .into_iter()
        .map(|(g, w)| GenreWeight {
            genre: g.to_owned(),
            weight: w,
        })
        .collect())
}

/// "For you" shelves (cached for a few hours; `refresh` rebuilds them).
pub async fn for_you(app: &AppHandle, refresh: bool) -> AppResult<Vec<ForYouShelf>> {
    let cache = app.state::<ForYouCache>();
    if !refresh
        && let Some((at, shelves)) = cache.0.lock().ok().and_then(|c| c.clone())
        && at.elapsed() < FOR_YOU_TTL
    {
        return Ok(shelves);
    }
    let shelves = build_for_you(app).await?;
    if let Ok(mut c) = cache.0.lock() {
        *c = Some((Instant::now(), shelves.clone()));
    }
    Ok(shelves)
}

async fn build_for_you(app: &AppHandle) -> AppResult<Vec<ForYouShelf>> {
    let state = app.state::<AppState>();
    let ytm = state
        .ytm
        .clone()
        .ok_or_else(|| AppError::new(ErrorCode::NotReady, "catalog unavailable"))?;
    let db = state.db().await?;
    let now = unix_now();
    let (artists, system, linked) = db.read(move |c| {
        Ok((
            taste::artist_affinity(c, now)?,
            playlists::list_system(c)?,
            playlists::spotify_made(c)?,
        ))
    })?;
    let mut shelves = Vec::new();

    // Sonora's own mixes by genre, decade and artist.
    let own: Vec<PlaylistInfo> = system
        .into_iter()
        .filter(|p| {
            p.system.as_deref().is_some_and(|k| {
                k.starts_with(crate::discovery::GENRE_PREFIX)
                    || k.starts_with(crate::discovery::DECADE_PREFIX)
                    || k.starts_with(crate::discovery::ARTIST_PREFIX)
            })
        })
        .collect();
    if !own.is_empty() {
        shelves.push(shelf("mixes", "", Vec::new(), Vec::new(), own));
    }

    // The base platform's mixes the mirror brought (Daily Mix, Radar...).
    if !linked.is_empty() {
        shelves.push(shelf("spotify", "", Vec::new(), Vec::new(), linked));
    }

    let heard: HashSet<String> = db.read(sonora_library::mixes::heard_track_ids)?;
    let known: HashSet<&str> = artists.iter().map(|a| a.id.as_str()).collect();
    let catalog_artists: Vec<&ArtistTaste> = artists
        .iter()
        .filter(|a| !a.id.starts_with("name:"))
        .collect();

    // "Because you listen to X": X's radio, without songs already heard.
    for a in catalog_artists.iter().take(BECAUSE_SHELVES) {
        let ids = vec![a.id.clone()];
        let seeds = db.read(move |c| taste::known_tracks_by(c, &ids, 1))?;
        let Some(seed) = seeds.first() else { continue };
        let w = WatchSeed {
            video_id: Some(seed.video_id.clone()),
            playlist_id: None,
            params: None,
        };
        let Ok(radio) = ytm.get_watch_playlist(&w, true, None).await else {
            continue;
        };
        let tracks: Vec<Track> = radio
            .tracks
            .into_iter()
            .filter(|t| !heard.contains(&t.video_id))
            .take(SHELF_SIZE)
            .collect();
        if !tracks.is_empty() {
            shelves.push(shelf("because", &a.name, tracks, Vec::new(), Vec::new()));
        }
    }

    // "Similar to X": related artists the listener doesn't play yet.
    for a in catalog_artists.iter().take(SIMILAR_SHELVES) {
        let Ok(page) = ytm.get_artist(&a.id).await else {
            continue;
        };
        let related: Vec<ArtistSummary> = page
            .related
            .into_iter()
            .filter(|r| !known.contains(r.id.as_str()))
            .take(SHELF_SIZE)
            .collect();
        if !related.is_empty() {
            shelves.push(shelf("similar", &a.name, Vec::new(), related, Vec::new()));
        }
    }

    // Playlists of the listener's main genres (never the genres they skip).
    let tags = db.read(taste::all_tags)?;
    for (genre, _) in taste::genre_weights(&artists, &tags)
        .into_iter()
        .take(GENRE_SHELVES)
    {
        let query = format!("{} hits", crate::dj::genre_query(genre));
        let Ok(page) = ytm
            .search(
                &query,
                Some(sonora_ytm::search::SearchFilter::FeaturedPlaylists),
                None,
            )
            .await
        else {
            continue;
        };
        let items: Vec<ShelfItem> = page
            .items
            .into_iter()
            .filter(|i| matches!(i, ShelfItem::Playlist(_)))
            .take(SHELF_SIZE)
            .collect();
        if !items.is_empty() {
            let mut s = shelf("genre", genre, Vec::new(), Vec::new(), Vec::new());
            s.catalog = items;
            shelves.push(s);
        }
    }
    Ok(shelves)
}

fn shelf(
    kind: &str,
    subject: &str,
    tracks: Vec<Track>,
    artists: Vec<ArtistSummary>,
    playlists: Vec<PlaylistInfo>,
) -> ForYouShelf {
    ForYouShelf {
        kind: kind.to_owned(),
        subject: subject.to_owned(),
        tracks,
        artists,
        playlists,
        catalog: Vec::new(),
    }
}
