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
pub const DISCOVER_WEEKLY: &str = "discover_weekly";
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
    if updated(&|k| k == DISCOVER_WEEKLY).is_none_or(|t| t < mixes::week_start(now)) {
        let n = weekly_discovery(&db, &ytm, now).await?;
        tracing::info!(tracks = n, "weekly discovery regenerated");
        changed(app);
    }
    if release_radar(&db, &ytm, now).await? {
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
async fn release_radar(db: &Arc<Database>, ytm: &Ytm, now: i64) -> Result<bool, String> {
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
        let mut found: Vec<AlbumSummary> =
            artist.albums.into_iter().chain(artist.singles).collect();
        // Newest first (stable: each carousel is already newest first).
        found.sort_by_key(|a| std::cmp::Reverse(a.year));
        db.write(move |c| releases::record(c, &id, &found, now))
            .await
            .map_err(|e| e.to_string())?;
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
    fn interleave_takes_turns() {
        let got: Vec<String> = interleave(vec![vec![t("a1"), t("a2"), t("a3")], vec![t("b1")]])
            .into_iter()
            .map(|x| x.video_id)
            .collect();
        assert_eq!(got, ["a1", "b1", "a2", "a3"]);
    }
}
