//! Bridges the player and Discord Rich Presence (off by default; needs the
//! Application ID of the user's own Discord app).

use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use sonora_audio::PlaybackState;
use sonora_common::models::TrackKind;
use sonora_integrations::discord::{DiscordPresence, Presence, Status};
use tauri::{AppHandle, Manager};

use crate::player::{Player, PlayerStateView};
use crate::state::AppState;

/// Cover size requested from YouTube's image server.
const COVER_PX: u32 = 512;
/// A position jump bigger than this (a seek) updates the time left.
const SEEK_SLACK_MS: i64 = 3000;

#[derive(Default)]
struct Last {
    app_id: Option<String>,
    /// Track id and playing, of the presence last sent.
    key: Option<(String, bool)>,
    started_at_ms: i64,
}

pub struct Discord {
    presence: DiscordPresence,
    last: Mutex<Last>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The configured application ID when the presence is enabled.
fn wanted_app_id(app: &AppHandle) -> Option<String> {
    let state = app.try_state::<AppState>()?;
    let settings = state.settings.lock().ok()?;
    let accounts = &settings.accounts;
    let id = accounts.discord_app_id.trim();
    (accounts.discord_presence && !id.is_empty()).then(|| id.to_owned())
}

fn presence_of(view: &PlayerStateView) -> Option<Presence> {
    let playing = matches!(
        view.status,
        PlaybackState::Playing | PlaybackState::Buffering | PlaybackState::Loading
    );
    let track = &view.current.as_ref()?.track;
    if !playing {
        return None;
    }
    let local = track.kind == TrackKind::Local;
    Some(Presence {
        title: track.title.clone(),
        artist: track.artist_names(),
        album: track.album.as_ref().map(|a| a.title.clone()),
        cover_url: track
            .thumbnail
            .as_ref()
            .filter(|_| !local)
            .map(|th| sonora_cache::images::sized_url(&th.url, COVER_PX)),
        link: (!local).then(|| format!("https://music.youtube.com/watch?v={}", track.video_id)),
        started_at_ms: now_ms() - view.position_ms as i64,
        duration_ms: track
            .duration_ms
            .or(Some(view.duration_ms))
            .filter(|d| *d > 0),
    })
}

impl Discord {
    fn update(&self, app: &AppHandle, view: &PlayerStateView) {
        let app_id = wanted_app_id(app);
        let mut last = self.last.lock().unwrap_or_else(|p| p.into_inner());
        let mut force = false;
        if app_id != last.app_id {
            self.presence.configure(app_id.clone());
            last.app_id = app_id;
            force = true;
        }
        if last.app_id.is_none() {
            last.key = None;
            return;
        }
        // A private session shows nothing.
        let private = app
            .try_state::<std::sync::Arc<crate::player::Player>>()
            .is_some_and(|p| p.private_session());
        let presence = presence_of(view).filter(|_| !private);
        let key = view
            .current
            .as_ref()
            .map(|e| (e.track.video_id.clone(), presence.is_some()));
        let started = presence.as_ref().map_or(0, |p| p.started_at_ms);
        let seeked = presence.is_some() && (started - last.started_at_ms).abs() > SEEK_SLACK_MS;
        if force || key != last.key || seeked {
            last.key = key;
            last.started_at_ms = started;
            self.presence.set(presence);
        }
    }

    pub fn status(&self) -> Status {
        self.presence.status()
    }
}

/// Starts the presence worker and follows the player.
pub fn start(app: &AppHandle) {
    let discord = Arc::new(Discord {
        presence: DiscordPresence::start(),
        last: Mutex::default(),
    });
    app.manage(discord.clone());
    let Some(player) = app.try_state::<Arc<Player>>() else {
        return;
    };
    let handle = app.clone();
    player.observe(move |view| discord.update(&handle, view));
}

/// Re-reads the settings (called when the accounts section changes).
pub fn apply(app: &AppHandle) {
    if let (Some(discord), Some(player)) = (
        app.try_state::<Arc<Discord>>(),
        app.try_state::<Arc<Player>>(),
    ) {
        discord.update(app, &player.state());
    }
}
