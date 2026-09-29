//! Silent playback soak test of the whole app (`SONORA_SOAK=<id>,<id>,…`):
//! mutes the player, plays the tracks, and every `SONORA_SOAK_STEP` seconds
//! (default 20) pauses, resumes and skips, logging how long each control took.
//! Dropouts are logged by the engine ("audio underrun"). Used to check that
//! playback never stutters and that pause and next answer at once.

use std::sync::Arc;
use std::time::{Duration, Instant};

use sonora_audio::PlaybackState;
use sonora_common::{Track, TrackKind};
use tauri::{AppHandle, Manager};

use crate::player::Player;
use crate::player::queue::PlayContext;

fn track(id: &str) -> Track {
    Track {
        video_id: id.to_owned(),
        title: format!("soak {id}"),
        artists: Vec::new(),
        album: None,
        duration_ms: None,
        thumbnail: None,
        explicit: false,
        kind: TrackKind::Song,
        year: None,
    }
}

/// Waits until `check` holds (polling), returning how long it took.
async fn until(
    player: &Player,
    limit: Duration,
    check: impl Fn(&Player) -> bool,
) -> Option<Duration> {
    let t = Instant::now();
    while t.elapsed() < limit {
        if check(player) {
            return Some(t.elapsed());
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    None
}

/// `SONORA_BRIDGE_PROBE=1`: reads the Spotify account through the web player
/// session (profile, liked songs, playlists, albums, artists, search) and
/// logs what came back. With `SONORA_BRIDGE_WRITE=1` it also likes a song
/// and unlikes it again.
fn probe_bridge(app: &AppHandle) {
    if std::env::var_os("SONORA_BRIDGE_PROBE").is_none() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        use sonora_sync::provider::{MusicProvider, TrackQuery};
        tokio::time::sleep(Duration::from_secs(5)).await;
        let sp = sonora_sync::spotify::SpotifyProvider::with_source(
            sonora_common::http::client(),
            crate::spotify_web::tokens(&app),
        );
        let t = Instant::now();
        let mut account = sp.account_name().await;
        if account.is_err() {
            // Not signed in on this profile yet: the user signs in once.
            tracing::warn!("BRIDGE waiting for the user to sign in");
            if let Err(e) = crate::spotify_web::sign_in_window(&app).await {
                tracing::warn!("BRIDGE sign-in failed: {e}");
                return;
            }
            account = sp.account_name().await;
        }
        match account {
            Ok(name) => tracing::warn!(ms = t.elapsed().as_millis() as u64, name, "BRIDGE account"),
            Err(e) => {
                tracing::warn!("BRIDGE account failed: {e}");
                return;
            }
        }
        let t = Instant::now();
        let likes = sp.saved_tracks(10_000).await;
        match &likes {
            Ok(l) => tracing::warn!(
                count = l.len(),
                ms = t.elapsed().as_millis() as u64,
                first = ?l.first().map(|x| (&x.title, &x.artists)),
                "BRIDGE liked songs"
            ),
            Err(e) => tracing::warn!("BRIDGE liked songs failed: {e}"),
        }
        match sp.list_playlists().await {
            Ok(lists) => {
                tracing::warn!(count = lists.len(), first = ?lists.first().map(|p| (&p.title, &p.owner, p.thumbnail.is_some())), "BRIDGE playlists");
                // One of the user's own (Spotify's DJ has no songs).
                let own = lists
                    .iter()
                    .find(|p| p.owner.as_deref() != Some("Spotify"))
                    .or(lists.first());
                if let Some(p) = own {
                    tracing::warn!(title = p.title, owner = ?p.owner, "BRIDGE reading playlist");
                    match sp.get_playlist_tracks(&p.id).await {
                        Ok(tr) => {
                            tracing::warn!(count = tr.len(), first = ?tr.first().map(|x| &x.title), "BRIDGE playlist tracks")
                        }
                        Err(e) => tracing::warn!("BRIDGE playlist tracks failed: {e}"),
                    }
                }
            }
            Err(e) => tracing::warn!("BRIDGE playlists failed: {e}"),
        }
        match sp.saved_albums().await {
            Ok(a) => {
                tracing::warn!(count = a.len(), first = ?a.first().map(|x| &x.name), "BRIDGE albums")
            }
            Err(e) => tracing::warn!("BRIDGE albums failed: {e}"),
        }
        match sp.followed_artists().await {
            Ok(a) => {
                tracing::warn!(count = a.len(), first = ?a.first().map(|x| &x.name), "BRIDGE artists")
            }
            Err(e) => tracing::warn!("BRIDGE artists failed: {e}"),
        }
        let query = TrackQuery {
            title: "Bohemian Rhapsody".into(),
            artists: vec!["Queen".into()],
            album: None,
            duration_ms: None,
            isrc: None,
        };
        let found = sp.search_tracks(&query, 5).await;
        match &found {
            Ok(f) => {
                tracing::warn!(count = f.len(), first = ?f.first().map(|x| (&x.id, &x.title, &x.artists)), "BRIDGE search")
            }
            Err(e) => tracing::warn!("BRIDGE search failed: {e}"),
        }
        match sp.search_items("album", "A Night at the Opera").await {
            Ok(f) => {
                tracing::warn!(count = f.len(), first = ?f.first().map(|x| &x.name), "BRIDGE album search")
            }
            Err(e) => tracing::warn!("BRIDGE album search failed: {e}"),
        }
        // One reversible write, only when asked: like a song that isn't
        // liked yet, check it shows up, then unlike it.
        if std::env::var_os("SONORA_BRIDGE_WRITE").is_none() {
            return;
        }
        let (Ok(likes), Ok(found)) = (likes, found) else {
            return;
        };
        let Some(pick) = found.iter().find(|f| !likes.iter().any(|l| l.id == f.id)) else {
            tracing::warn!("BRIDGE write skipped: every result is already liked");
            return;
        };
        let uri = vec![format!("spotify:track:{}", pick.id)];
        let liked = sp.set_saved(&uri, true).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        let seen = sp
            .saved_tracks(20)
            .await
            .map(|l| l.iter().any(|x| x.id == pick.id));
        let unliked = sp.set_saved(&uri, false).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        let gone = sp
            .saved_tracks(20)
            .await
            .map(|l| !l.iter().any(|x| x.id == pick.id));
        tracing::warn!(
            track = pick.title,
            liked = ?liked.map_err(|e| e.to_string()),
            seen = ?seen.map_err(|e| e.to_string()),
            unliked = ?unliked.map_err(|e| e.to_string()),
            gone = ?gone.map_err(|e| e.to_string()),
            "BRIDGE like round trip"
        );
    });
}

pub fn start_if_requested(app: &AppHandle) {
    probe_bridge(app);
    let Ok(list) = std::env::var("SONORA_SOAK") else {
        return;
    };
    let ids: Vec<String> = list
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    let step = std::env::var("SONORA_SOAK_STEP")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(20u64);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Let the database and settings load first.
        tokio::time::sleep(Duration::from_secs(8)).await;
        let Some(player) = app.try_state::<Arc<Player>>().map(|p| p.inner().clone()) else {
            return;
        };
        // Silent: the user may be away.
        player.set_volume(0.0);
        tracing::warn!(tracks = ids.len(), step, "SOAK start (muted)");
        player.play(
            PlayContext::Tracks,
            ids.iter().map(|i| track(i)).collect(),
            0,
        );
        let playing = |p: &Player| p.state().status == PlaybackState::Playing;
        match until(&player, Duration::from_secs(20), playing).await {
            Some(t) => tracing::warn!(ms = t.as_millis() as u64, "SOAK first track playing"),
            None => tracing::warn!("SOAK first track did not start in 20 s"),
        }
        for round in 1..ids.len() {
            tokio::time::sleep(Duration::from_secs(step)).await;
            player.set_volume(0.0);
            let t = Instant::now();
            player.pause();
            let paused = until(&player, Duration::from_secs(5), |p| {
                p.state().status == PlaybackState::Paused
            })
            .await;
            tracing::warn!(round, pause_ms = ?paused.map(|d| d.as_millis()), call_us = t.elapsed().as_micros() as u64, "SOAK pause");
            tokio::time::sleep(Duration::from_secs(1)).await;
            player.resume();
            let _ = until(&player, Duration::from_secs(5), playing).await;
            tokio::time::sleep(Duration::from_secs(2)).await;
            let before = player.state().current.map(|e| e.track.video_id);
            player.next();
            let next = until(&player, Duration::from_secs(15), |p| {
                let s = p.state();
                s.status == PlaybackState::Playing && s.current.map(|e| e.track.video_id) != before
            })
            .await;
            tracing::warn!(round, next_ms = ?next.map(|d| d.as_millis()), "SOAK next");
        }
        tokio::time::sleep(Duration::from_secs(step)).await;
        player.pause();
        tracing::warn!("SOAK done");
    });
}
