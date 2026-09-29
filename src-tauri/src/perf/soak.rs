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

/// `SONORA_BRIDGE_PROBE=1`: checks that the hidden Spotify web player hands
/// over a token (an anonymous one is enough to prove the capture works).
fn probe_bridge(app: &AppHandle) {
    if std::env::var_os("SONORA_BRIDGE_PROBE").is_none() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let t = Instant::now();
        let tokens = crate::spotify_web::tokens(&app);
        let result = sonora_sync::spotify::TokenSource::token(tokens.as_ref(), false).await;
        match result {
            Ok(tok) => {
                tracing::warn!(
                    ms = t.elapsed().as_millis() as u64,
                    prefix = &tok[..tok.len().min(6)],
                    "BRIDGE token captured"
                );
                // Does the public Web API accept the web player's token?
                let http = sonora_common::http::client();
                for url in [
                    "https://api.spotify.com/v1/search?q=queen&type=track&limit=1",
                    "https://api.spotify.com/v1/me",
                ] {
                    match http.get(url).bearer_auth(&tok).send().await {
                        Ok(r) => {
                            let status = r.status();
                            let body = r.text().await.unwrap_or_default();
                            tracing::warn!(url, %status, body = &body[..body.len().min(200)], "BRIDGE api");
                        }
                        Err(e) => tracing::warn!(url, "BRIDGE api error: {e}"),
                    }
                }
            }
            Err(e) => tracing::warn!(ms = t.elapsed().as_millis() as u64, "BRIDGE result: {e}"),
        }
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
