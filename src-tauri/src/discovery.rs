//! Discovery (docs/specs/discovery.md): daily mixes (regenerated once a
//! day), weekly discovery (on Mondays) and the release radar (artists checked
//! every 12 h, 20 per cycle). Everything runs in the background, stored as
//! read-only "system" playlists; the UI is told through `LibraryChanged`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use sonora_common::cache::unix_now;
use sonora_common::{AlbumSummary, Track, WatchSeed};
use sonora_library::mixes::{self, DAY, MAX_MIXES, MIX_SIZE, PlayRow, WINDOW_DAYS};
use sonora_library::playlists::{self, PlaylistInfo};
use sonora_library::{Database, releases};
use sonora_ytm::Ytm;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::events::{LibraryChanged, LibraryScope};
use crate::state::AppState;

const CYCLE: Duration = Duration::from_secs(3600);
const STARTUP_DELAY: Duration = Duration::from_secs(20);
/// Pause between catalog requests, to stay gentle.
const REQUEST_GAP: Duration = Duration::from_millis(400);
const DISCOVERY_SIZE: usize = 30;
const RADAR_SIZE: usize = 50;
/// Artists above this recency-weighted score are "already heavily listened".
const HEAVY_SCORE: f64 = 3.0;

pub const DAILY_PREFIX: &str = "daily_mix:";
pub const GENRE_PREFIX: &str = "genre_mix:";
pub const DECADE_PREFIX: &str = "decade_mix:";
pub const ARTIST_PREFIX: &str = "artist_mix:";
/// Genres below this share of the listening get no mix.
const GENRE_MIN_SHARE: f64 = 0.08;
const MAX_GENRE_MIXES: usize = 4;
const MAX_DECADE_MIXES: usize = 2;
const MAX_ARTIST_MIXES: usize = 3;
/// Songs a decade needs before it gets a mix.
const DECADE_MIN_SONGS: usize = 15;
pub const DISCOVER_WEEKLY: &str = "discover_weekly";
/// The weekly genre discovery (its stored name is the genre id).
pub const DISCOVER_GENRE: &str = "discover_genre";
pub const RELEASE_RADAR: &str = "release_radar";

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(STARTUP_DELAY).await;
        loop {
            if let Err(e) = cycle(&app).await {
                tracing::debug!("discovery cycle: {e}");
            }
            tokio::time::sleep(CYCLE).await;
        }
    });
}

fn changed(app: &AppHandle) {
    let event = LibraryChanged {
        scope: LibraryScope::Mixes,
        playlist_id: None,
    };
    if let Err(e) = event.emit(app) {
        tracing::debug!("cannot emit mixes change: {e}");
    }
}

async fn cycle(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let offline = state.settings.lock().is_ok_and(|s| s.storage.offline_mode);
    if offline {
        return Ok(());
    }
    let Some(ytm) = state.ytm.clone() else {
        return Ok(());
    };
    let db = state.db().await.map_err(|e| e.message)?;
    let now = unix_now();
    let system = read(&db, playlists::list_system).await?;
    let updated = |pred: &dyn Fn(&str) -> bool| {
        system
            .iter()
            .filter(|p| p.system.as_deref().is_some_and(pred))
            .map(|p| p.updated_at)
            .min()
    };

    if updated(&|k| k.starts_with(DAILY_PREFIX)).is_none_or(|t| t < mixes::day_start(now)) {
        let n = daily_mixes(&db, &ytm, now).await?;
        tracing::info!(mixes = n, "daily mixes regenerated");
        changed(app);
    }
    let own = |k: &str| {
        k.starts_with(GENRE_PREFIX) || k.starts_with(DECADE_PREFIX) || k.starts_with(ARTIST_PREFIX)
    };
    if updated(&own).is_none_or(|t| t < mixes::day_start(now)) {
        let n = sonora_mixes(&db, &ytm, now).await?;
        tracing::info!(mixes = n, "genre, decade and artist mixes regenerated");
        changed(app);
    }
    let weekly_at = updated(&|k| k == DISCOVER_WEEKLY);
    let stale = weekly_at.is_none_or(|t| t < mixes::week_start(now));
    match (weekly_from(&state), base_weekly(&state, &db).await?) {
        // Spotify's own, refreshed by the mirror: copied whenever it changed
        // (Spotify renews it on Mondays).
        (WeeklyFrom::Spotify, Some((id, at))) => {
            if weekly_at.is_none_or(|t| t < at) {
                let n = copy_weekly(&db, &id).await?;
                tracing::info!(tracks = n, "weekly discovery copied from Spotify");
                changed(app);
            }
        }
        (WeeklyFrom::Ytm, _) if stale => {
            let n = match ytm_weekly(&ytm).await {
                Some(tracks) => store_weekly(&db, tracks, "YouTube Music").await?,
                None => weekly_discovery(&db, &ytm, now).await?,
            };
            tracing::info!(tracks = n, "weekly discovery refreshed (YouTube Music)");
            changed(app);
        }
        (WeeklyFrom::Ytm, _) => {}
        _ if stale => {
            let n = weekly_discovery(&db, &ytm, now).await?;
            tracing::info!(tracks = n, "weekly discovery regenerated");
            changed(app);
        }
        _ => {}
    }
    // Genre discovery like Spotify's: one of the listener's genres a week.
    if updated(&|k| k == DISCOVER_GENRE).is_none_or(|t| t < mixes::week_start(now)) {
        let n = genre_weekly(&db, &ytm, now).await?;
        tracing::info!(tracks = n, "genre weekly discovery regenerated");
        changed(app);
    }
    if release_radar(app, &db, &ytm, now).await? {
        changed(app);
    }
    Ok(())
}

async fn read<R: Send + 'static>(
    db: &Arc<Database>,
    f: impl FnOnce(&sonora_library::Connection) -> sonora_library::Result<R> + Send + 'static,
) -> Result<R, String> {
    let db = db.clone();
    tauri::async_runtime::spawn_blocking(move || db.read(f))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

async fn radio(ytm: &Ytm, video_id: &str) -> Vec<Track> {
    tokio::time::sleep(REQUEST_GAP).await;
    let seed = WatchSeed {
        video_id: Some(video_id.to_owned()),
        playlist_id: None,
        params: None,
    };
    match ytm.get_watch_playlist(&seed, true, None).await {
        Ok(w) => w.tracks,
        Err(e) => {
            tracing::debug!(video_id, "radio failed: {e}");
            Vec::new()
        }
    }
}

/// Takes one from each list in turn.
fn interleave(lists: Vec<Vec<Track>>) -> Vec<Track> {
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = Vec::new();
    for i in 0..longest {
        for l in &lists {
            if let Some(t) = l.get(i) {
                out.push(t.clone());
            }
        }
    }
    out
}

fn names_of(plays: &[PlayRow]) -> HashMap<String, String> {
    plays
        .iter()
        .map(|p| (p.artist.clone(), p.artist_name.clone()))
        .collect()
}

fn describe(group: &[String], names: &HashMap<String, String>) -> String {
    group
        .iter()
        .take(3)
        .filter_map(|a| names.get(a).cloned())
        .collect::<Vec<_>>()
        .join(", ")
}

async fn daily_mixes(db: &Arc<Database>, ytm: &Ytm, now: i64) -> Result<usize, String> {
    let plays = read(db, move |c| mixes::plays_since(c, now - WINDOW_DAYS * DAY)).await?;
    let names = names_of(&plays);
    let recent: HashSet<String> = plays.iter().map(|p| p.track_id.clone()).collect();
    let mut kept = Vec::new();
    for group in mixes::artist_groups(&plays, now) {
        if kept.len() >= MAX_MIXES {
            break;
        }
        let ids: Vec<String> = mixes::group_tracks(&plays, &group, now)
            .into_iter()
            .take(MIX_SIZE)
            .collect();
        // Short histories still get mixes: radios fill what is missing.
        if ids.is_empty() {
            continue;
        }
        let known = read(db, move |c| mixes::tracks_by_ids(c, &ids)).await?;
        let mut radios = Vec::new();
        for seed in known.iter().take(3) {
            let fresh: Vec<Track> = radio(ytm, &seed.video_id)
                .await
                .into_iter()
                .filter(|t| !recent.contains(&t.video_id))
                .collect();
            radios.push(fresh);
        }
        let mix = mixes::assemble_mix(&known, &interleave(radios), MIX_SIZE);
        let n = kept.len() + 1;
        let kind = format!("{DAILY_PREFIX}{n}");
        let (name, desc) = (format!("Daily Mix {n}"), describe(&group, &names));
        let k = kind.clone();
        db.write(move |c| playlists::upsert_system(c, &k, &name, Some(&desc), &mix))
            .await
            .map_err(|e| e.to_string())?;
        kept.push(kind);
    }
    let keep = kept.clone();
    db.write(move |c| playlists::remove_system_except(c, DAILY_PREFIX, &keep))
        .await
        .map_err(|e| e.to_string())?;
    Ok(kept.len())
}

/// Sonora's own mixes (T5.10): one per main genre the listener plays (from
/// MusicBrainz tags), per decade with enough songs, and per top artist.
/// Half known songs, half new ones from radios, regenerated daily.
async fn sonora_mixes(db: &Arc<Database>, ytm: &Ytm, now: i64) -> Result<usize, String> {
    use sonora_library::taste;
    let artists = read(db, move |c| taste::artist_affinity(c, now)).await?;
    let tags = read(db, taste::all_tags).await?;
    let heard = read(db, mixes::heard_track_ids).await?;
    let mut kept: Vec<String> = Vec::new();
    let store = |kind: String, name: String, desc: String, mix: Vec<Track>| {
        let db = db.clone();
        async move {
            if mix.len() < 10 {
                return Ok::<Option<String>, String>(None);
            }
            let k = kind.clone();
            db.write(move |c| playlists::upsert_system(c, &k, &name, Some(&desc), &mix))
                .await
                .map_err(|e| e.to_string())?;
            Ok(Some(kind))
        }
    };

    // By genre.
    let genres: Vec<&'static str> = taste::genre_weights(&artists, &tags)
        .into_iter()
        .filter(|(_, w)| *w >= GENRE_MIN_SHARE)
        .map(|(g, _)| g)
        .take(MAX_GENRE_MIXES)
        .collect();
    for genre in genres {
        let who: Vec<String> = taste::artists_of_genre(genre, &artists, &tags)
            .into_iter()
            .take(8)
            .map(|a| a.id.clone())
            .collect();
        let ids = who.clone();
        let known = read(db, move |c| taste::known_tracks_by(c, &ids, MIX_SIZE)).await?;
        let mut radios = Vec::new();
        for seed in known.iter().take(3) {
            radios.push(
                radio(ytm, &seed.video_id)
                    .await
                    .into_iter()
                    .filter(|t| !heard.contains(&t.video_id))
                    .collect(),
            );
        }
        let mix = mixes::assemble_mix(&known, &interleave(radios), MIX_SIZE);
        if let Some(k) = store(
            format!("{GENRE_PREFIX}{genre}"),
            genre.to_owned(),
            String::new(),
            mix,
        )
        .await?
        {
            kept.push(k);
        }
    }

    // By decade.
    let decades = read(db, |c| taste::decades(c, DECADE_MIN_SONGS)).await?;
    for (decade, _) in decades.into_iter().take(MAX_DECADE_MIXES) {
        let known = read(db, move |c| taste::decade_tracks(c, decade, MIX_SIZE)).await?;
        let mut radios = Vec::new();
        for seed in known.iter().take(2) {
            radios.push(
                radio(ytm, &seed.video_id)
                    .await
                    .into_iter()
                    .filter(|t| t.year.is_none_or(|y| (i64::from(y) / 10) * 10 == decade))
                    .collect(),
            );
        }
        let mix = mixes::assemble_mix(&known, &interleave(radios), MIX_SIZE);
        if let Some(k) = store(
            format!("{DECADE_PREFIX}{decade}"),
            decade.to_string(),
            String::new(),
            mix,
        )
        .await?
        {
            kept.push(k);
        }
    }

    // By artist (their radio, which brings similar artists too).
    for a in artists
        .iter()
        .filter(|a| !a.id.starts_with("name:"))
        .take(MAX_ARTIST_MIXES)
    {
        let ids = vec![a.id.clone()];
        let known = read(db, move |c| taste::known_tracks_by(c, &ids, 15)).await?;
        let Some(seed) = known.first() else { continue };
        let fresh = radio(ytm, &seed.video_id).await;
        let mix = mixes::assemble_mix(&known, &fresh, MIX_SIZE);
        if let Some(k) = store(
            format!("{ARTIST_PREFIX}{}", a.id),
            a.name.clone(),
            a.name.clone(),
            mix,
        )
        .await?
        {
            kept.push(k);
        }
    }

    for prefix in [GENRE_PREFIX, DECADE_PREFIX, ARTIST_PREFIX] {
        let keep = kept.clone();
        db.write(move |c| playlists::remove_system_except(c, prefix, &keep))
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(kept.len())
}

/// "New from <artist>": a system notification (PC and Android), unless the
/// listener turned them off.
fn announce_release(app: &AppHandle, artist: &str, album: &AlbumSummary) {
    use tauri_plugin_notification::{NotificationExt, PermissionState};
    let state = app.state::<AppState>();
    let (on, english) = state
        .settings
        .lock()
        .map(|s| {
            (
                s.library.notify_releases,
                matches!(s.appearance.language, sonora_common::settings::Language::En),
            )
        })
        .unwrap_or((false, false));
    if !on {
        return;
    }
    let n = app.notification();
    if n.permission_state()
        .is_ok_and(|p| p != PermissionState::Granted)
        && n.request_permission()
            .is_ok_and(|p| p != PermissionState::Granted)
    {
        return;
    }
    let title = if english {
        format!("New from {artist}")
    } else {
        format!("Nuevo de {artist}")
    };
    if let Err(e) = n.builder().title(title).body(&album.title).show() {
        tracing::debug!("release notification not shown: {e}");
        return;
    }
    use tauri_specta::Event;
    let _ = crate::events::ReleaseAnnounced {
        album_id: album.id.clone(),
        title: album.title.clone(),
        artist: artist.to_owned(),
    }
    .emit(app);
}

/// Spotify's "Discover Weekly" (id, last refresh) when the user takes it
/// from the base platform and the mirror brought it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WeeklyFrom {
    Spotify,
    Ytm,
    Sonora,
}

/// Where the weekly discovery comes from (setting; "auto" = base platform).
fn weekly_from(state: &AppState) -> WeeklyFrom {
    use sonora_common::settings::WeeklySource;
    let Ok(s) = state.settings.lock() else {
        return WeeklyFrom::Sonora;
    };
    match s.library.weekly_source {
        WeeklySource::Spotify => WeeklyFrom::Spotify,
        WeeklySource::Ytm => WeeklyFrom::Ytm,
        WeeklySource::Sonora => WeeklyFrom::Sonora,
        WeeklySource::Auto if !s.library.weekly_from_base => WeeklyFrom::Sonora,
        WeeklySource::Auto if s.accounts.spotify_user.is_some() => WeeklyFrom::Spotify,
        WeeklySource::Auto if state.ytm.as_ref().is_some_and(|y| y.client().has_session()) => {
            WeeklyFrom::Ytm
        }
        WeeklySource::Auto => WeeklyFrom::Sonora,
    }
}

/// Spotify's "Discover Weekly" (id, last refresh) when it is the source and
/// the mirror brought it.
async fn base_weekly(
    state: &AppState,
    db: &Arc<Database>,
) -> Result<Option<(String, i64)>, String> {
    if weekly_from(state) != WeeklyFrom::Spotify {
        return Ok(None);
    }
    read(db, playlists::spotify_discover_weekly).await
}

/// YouTube Music's own discovery mix ("Discover Mix" / "Mix de
/// descubrimientos" on the signed-in home page), if it has one.
async fn ytm_weekly(ytm: &Ytm) -> Option<Vec<Track>> {
    let home = ytm.get_home().await.ok()?;
    let id = home
        .shelves
        .iter()
        .flat_map(|s| s.items.iter())
        .find_map(|i| match i {
            sonora_common::ShelfItem::Playlist(p) => {
                let t = p.title.to_lowercase();
                (t.contains("discover") || t.contains("descubr")).then(|| p.id.clone())
            }
            _ => None,
        })?;
    let list = ytm.get_playlist_all(&id, 100).await.ok()?;
    (!list.tracks.is_empty()).then_some(list.tracks)
}

async fn store_weekly(db: &Arc<Database>, tracks: Vec<Track>, from: &str) -> Result<usize, String> {
    let n = tracks.len();
    let from = from.to_owned();
    db.write(move |c| {
        playlists::upsert_system(c, DISCOVER_WEEKLY, "Discover Weekly", Some(&from), &tracks)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(n)
}

async fn copy_weekly(db: &Arc<Database>, from: &str) -> Result<usize, String> {
    let id = from.to_owned();
    let items = read(db, move |c| playlists::items_range(c, &id, 0, 500)).await?;
    let tracks: Vec<Track> = items.into_iter().map(|i| i.track).collect();
    if tracks.is_empty() {
        return Ok(0);
    }
    let n = tracks.len();
    db.write(move |c| {
        playlists::upsert_system(
            c,
            DISCOVER_WEEKLY,
            "Discover Weekly",
            Some("Spotify"),
            &tracks,
        )
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(n)
}

/// "Refresh" on the weekly discovery: brings the base platform's again
/// (after a mirror run) or makes Sonora's own anew.
pub async fn refresh_weekly(app: &AppHandle) -> Result<usize, String> {
    let state = app.state::<AppState>();
    let ytm = state.ytm.clone().ok_or("catalog unavailable")?;
    let db = state.db().await.map_err(|e| e.message)?;
    if base_weekly(&state, &db).await?.is_some() {
        let _ = crate::mirror::run_once(app).await;
    }
    let n = match (weekly_from(&state), base_weekly(&state, &db).await?) {
        (_, Some((id, _))) => copy_weekly(&db, &id).await?,
        (WeeklyFrom::Ytm, _) => match ytm_weekly(&ytm).await {
            Some(tracks) => store_weekly(&db, tracks, "YouTube Music").await?,
            None => weekly_discovery(&db, &ytm, unix_now()).await?,
        },
        _ => weekly_discovery(&db, &ytm, unix_now()).await?,
    };
    let _ = genre_weekly(&db, &ytm, unix_now()).await;
    changed(app);
    Ok(n)
}

/// "Discover Weekly · <genre>": 30 songs never heard, from radios of the
/// listener's artists of this week's genre (genres take turns by week).
async fn genre_weekly(db: &Arc<Database>, ytm: &Ytm, now: i64) -> Result<usize, String> {
    use sonora_library::taste;
    let artists = read(db, move |c| taste::artist_affinity(c, now)).await?;
    let tags = read(db, taste::all_tags).await?;
    let genres: Vec<&'static str> = taste::genre_weights(&artists, &tags)
        .into_iter()
        .filter(|(_, w)| *w >= 0.05)
        .map(|(g, _)| g)
        .take(6)
        .collect();
    if genres.is_empty() {
        return Ok(0);
    }
    let week = (now / (7 * DAY)) as usize;
    let genre = genres[week % genres.len()];
    let heard = read(db, mixes::heard_track_ids).await?;
    let seeds: Vec<String> = taste::artists_of_genre(genre, &artists, &tags)
        .into_iter()
        .take(6)
        .map(|a| a.id.clone())
        .collect();
    let known = read(db, move |c| taste::known_tracks_by(c, &seeds, 6)).await?;
    let mut radios = Vec::new();
    for seed in known.iter().take(5) {
        radios.push(radio(ytm, &seed.video_id).await);
    }
    let mut seen = HashSet::new();
    let picks: Vec<Track> = interleave(radios)
        .into_iter()
        .filter(|t| !heard.contains(&t.video_id) && seen.insert(t.video_id.clone()))
        .take(DISCOVERY_SIZE)
        .collect();
    if picks.is_empty() {
        return Ok(0);
    }
    let n = picks.len();
    let g = genre.to_owned();
    db.write(move |c| playlists::upsert_system(c, DISCOVER_GENRE, &g, Some(&g), &picks))
        .await
        .map_err(|e| e.to_string())?;
    Ok(n)
}

async fn weekly_discovery(db: &Arc<Database>, ytm: &Ytm, now: i64) -> Result<usize, String> {
    let month = read(db, move |c| mixes::plays_since(c, now - 30 * DAY)).await?;
    let window = read(db, move |c| mixes::plays_since(c, now - WINDOW_DAYS * DAY)).await?;
    let heard = read(db, mixes::heard_track_ids).await?;
    let heavy: HashSet<String> = mixes::artist_scores(&window, now)
        .into_iter()
        .filter(|(_, s)| *s >= HEAVY_SCORE)
        .map(|(a, _)| a)
        .collect();
    let artist_scores = mixes::artist_scores(&month, now);
    let mut top: Vec<(&String, &f64)> = artist_scores.iter().filter(|(_, s)| **s > 0.0).collect();
    top.sort_by(|a, b| b.1.total_cmp(a.1).then_with(|| a.0.cmp(b.0)));
    // Seed each top artist's radio with their best track.
    let track_scores = mixes::track_scores(&month, now);
    let mut radios = Vec::new();
    for (artist, _) in top.into_iter().take(10) {
        let best = month
            .iter()
            .filter(|p| &p.artist == artist)
            .max_by(|a, b| track_scores[&a.track_id].total_cmp(&track_scores[&b.track_id]));
        if let Some(p) = best {
            radios.push(radio(ytm, &p.track_id).await);
        }
    }
    let picks = mixes::pick_discoveries(&interleave(radios), &heard, &heavy, DISCOVERY_SIZE);
    if picks.is_empty() {
        return Ok(0);
    }
    let n = picks.len();
    db.write(move |c| {
        playlists::upsert_system(c, DISCOVER_WEEKLY, "Discover Weekly", None, &picks)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(n)
}

/// Checks due artists; rebuilds the radar playlist when something was checked.
async fn release_radar(
    app: &AppHandle,
    db: &Arc<Database>,
    ytm: &Ytm,
    now: i64,
) -> Result<bool, String> {
    let due = read(db, move |c| releases::artists_to_check(c, now, 20)).await?;
    if due.is_empty() {
        return Ok(false);
    }
    for id in due {
        tokio::time::sleep(REQUEST_GAP).await;
        let artist = match ytm.get_artist(&id).await {
            Ok(a) => a,
            Err(e) => {
                tracing::debug!(artist = id, "release check failed: {e}");
                continue;
            }
        };
        let name = artist.name.clone();
        let mut found: Vec<AlbumSummary> =
            artist.albums.into_iter().chain(artist.singles).collect();
        // Newest first (stable: each carousel is already newest first).
        found.sort_by_key(|a| std::cmp::Reverse(a.year));
        let fresh = db
            .write(move |c| releases::record(c, &id, &found, now))
            .await
            .map_err(|e| e.to_string())?;
        for album in fresh.iter().take(3) {
            announce_release(app, &name, album);
        }
    }
    let recent = read(db, move |c| releases::recent(c, now - releases::RECENT_S)).await?;
    let mut tracks = Vec::new();
    for album in recent.iter().take(10) {
        if tracks.len() >= RADAR_SIZE {
            break;
        }
        tokio::time::sleep(REQUEST_GAP).await;
        match ytm.get_album(&album.id).await {
            Ok(a) => tracks.extend(a.tracks),
            Err(e) => tracing::debug!(album = album.id, "radar album failed: {e}"),
        }
    }
    tracks.truncate(RADAR_SIZE);
    if tracks.is_empty() {
        db.write(|c| playlists::remove_system_except(c, RELEASE_RADAR, &[]))
            .await
            .map_err(|e| e.to_string())?;
    } else {
        db.write(move |c| {
            playlists::upsert_system(c, RELEASE_RADAR, "Release Radar", None, &tracks)
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    Ok(true)
}

/// Generated playlists for the home view.
pub async fn system_playlists(state: &AppState) -> Result<Vec<PlaylistInfo>, String> {
    let db = state.db().await.map_err(|e| e.message)?;
    read(&db, playlists::list_system).await
}

/// Releases first seen in the last two weeks.
pub async fn new_releases(state: &AppState) -> Result<Vec<AlbumSummary>, String> {
    let db = state.db().await.map_err(|e| e.message)?;
    let since = unix_now() - releases::RECENT_S;
    read(&db, move |c| releases::recent(c, since)).await
}

/// Songs shown under a playlist (T5.4).
const RECOMMEND_SIZE: usize = 10;
/// Seeds per round of recommendations.
const RECOMMEND_SEEDS: usize = 3;

/// "Recommended songs" for a playlist, like Spotify's: radios of a few of
/// its songs, ranked by how many radios agree, without what it already has.
/// `round` picks other seeds (the "Refresh" button).
pub async fn playlist_recommendations(
    state: &AppState,
    playlist_id: &str,
    round: u32,
) -> Result<Vec<Track>, String> {
    let ytm = state.ytm.clone().ok_or("catalog unavailable")?;
    let db = state.db().await.map_err(|e| e.message)?;
    let id = playlist_id.to_owned();
    let items = read(&db, move |c| playlists::items_range(c, &id, 0, 500)).await?;
    let have: Vec<Track> = items.into_iter().map(|i| i.track).collect();
    let seeds = recommendation_seeds(&have, round, RECOMMEND_SEEDS);
    let mut radios = Vec::new();
    for seed in seeds {
        radios.push(radio(&ytm, &seed).await);
    }
    let hidden = read(&db, sonora_library::hidden::get).await?;
    Ok(hidden
        .filter(rank_recommendations(&have, radios, RECOMMEND_SIZE * 2))
        .into_iter()
        .take(RECOMMEND_SIZE)
        .collect())
}

/// Seeds spread over the playlist, shifted by `round`.
fn recommendation_seeds(tracks: &[Track], round: u32, n: usize) -> Vec<String> {
    let usable: Vec<&Track> = tracks
        .iter()
        .filter(|t| t.kind != sonora_common::TrackKind::Local)
        .collect();
    if usable.is_empty() {
        return Vec::new();
    }
    let step = (usable.len() / n).max(1);
    let mut out: Vec<String> = (0..n)
        .map(|k| {
            usable[(round as usize * 7 + k * step) % usable.len()]
                .video_id
                .clone()
        })
        .collect();
    out.dedup();
    out
}

/// Songs most radios agree on first (then in radio order), minus the
/// playlist's own songs and repeats.
fn rank_recommendations(have: &[Track], radios: Vec<Vec<Track>>, size: usize) -> Vec<Track> {
    let skip: HashSet<&str> = have.iter().map(|t| t.video_id.as_str()).collect();
    let mut votes: HashMap<String, usize> = HashMap::new();
    for r in &radios {
        for t in r {
            *votes.entry(t.video_id.clone()).or_default() += 1;
        }
    }
    let mut seen = HashSet::new();
    let mut ordered: Vec<(usize, usize, Track)> = interleave(radios)
        .into_iter()
        .enumerate()
        .filter(|(_, t)| !skip.contains(t.video_id.as_str()) && seen.insert(t.video_id.clone()))
        .map(|(i, t)| (votes.get(&t.video_id).copied().unwrap_or(0), i, t))
        .collect();
    ordered.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    ordered.into_iter().take(size).map(|(_, _, t)| t).collect()
}

#[cfg(test)]
mod tests {
    use sonora_common::TrackKind;

    use super::*;

    fn t(id: &str) -> Track {
        Track {
            video_id: id.into(),
            title: id.into(),
            artists: vec![],
            album: None,
            duration_ms: None,
            thumbnail: None,
            explicit: false,
            kind: TrackKind::Song,
            year: None,
        }
    }

    #[test]
    fn recommendations_skip_the_playlist_and_favor_agreement() {
        let have = vec![t("a"), t("b")];
        let radios = vec![vec![t("a"), t("x"), t("y")], vec![t("b"), t("y"), t("z")]];
        let got: Vec<String> = rank_recommendations(&have, radios, 10)
            .into_iter()
            .map(|x| x.video_id)
            .collect();
        // y is in both radios; a and b are already in the playlist.
        assert_eq!(got, ["y", "x", "z"]);
    }

    #[test]
    fn seeds_rotate_with_the_round() {
        let tracks: Vec<Track> = (0..9).map(|i| t(&i.to_string())).collect();
        let first = recommendation_seeds(&tracks, 0, 3);
        assert_eq!(first, ["0", "3", "6"]);
        assert_ne!(recommendation_seeds(&tracks, 1, 3), first);
        assert!(recommendation_seeds(&[], 0, 3).is_empty());
    }

    #[test]
    fn interleave_takes_turns() {
        let got: Vec<String> = interleave(vec![vec![t("a1"), t("a2"), t("a3")], vec![t("b1")]])
            .into_iter()
            .map(|x| x.video_id)
            .collect();
        assert_eq!(got, ["a1", "b1", "a2", "a3"]);
    }
}
