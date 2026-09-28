//! Discord Rich Presence: "Listening to {title}" by {artist}, with the cover
//! and the time left. A worker thread owns the IPC connection. When Discord
//! is not running it retries quietly every 30 s: one debug line per outage,
//! never an error per update.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use discord_rich_presence::activity::{
    Activity, ActivityType, Assets, StatusDisplayType, Timestamps,
};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};

/// How often to look for Discord again while it is closed.
const RETRY: Duration = Duration::from_secs(30);
/// Discord rejects texts shorter than 2 or longer than 128 characters.
const MAX_TEXT: usize = 128;
/// Longest image URL Discord accepts as an asset.
const MAX_IMAGE_URL: usize = 256;

/// What is playing, as shown in Discord.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presence {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// Public `https` cover URL; anything else is not shown.
    pub cover_url: Option<String>,
    /// Link of the title (the song on YouTube Music), if public.
    pub link: Option<String>,
    /// Unix time in ms at which the song would have started (now − position).
    pub started_at_ms: i64,
    pub duration_ms: Option<u64>,
}

/// Connection state, for Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Disabled or no application ID.
    Off,
    /// Enabled, Discord is not running (or refused the connection).
    Waiting,
    Connected,
}

impl Status {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Waiting,
            2 => Self::Connected,
            _ => Self::Off,
        }
    }
}

enum Msg {
    Configure(Option<String>),
    Set(Option<Presence>),
}

/// Handle to the presence worker. Dropping it stops the worker, which
/// clears the presence first.
pub struct DiscordPresence {
    tx: Sender<Msg>,
    status: Arc<AtomicU8>,
}

impl DiscordPresence {
    /// Starts the worker, disabled until [`configure`](Self::configure).
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(AtomicU8::new(0));
        let shared = status.clone();
        let spawned = thread::Builder::new()
            .name("discord-presence".into())
            .spawn(move || Worker::new(shared).run(&rx));
        if let Err(e) = spawned {
            tracing::warn!("discord presence thread: {e}");
        }
        Self { tx, status }
    }

    /// Sets the Discord application ID, or `None` to disconnect.
    pub fn configure(&self, app_id: Option<String>) {
        let _ = self.tx.send(Msg::Configure(app_id));
    }

    /// Shows what is playing, or clears it (`None`: paused or stopped).
    pub fn set(&self, presence: Option<Presence>) {
        let _ = self.tx.send(Msg::Set(presence));
    }

    pub fn status(&self) -> Status {
        Status::from_u8(self.status.load(Ordering::Relaxed))
    }
}

/// A Discord application ID is a snowflake: digits only.
pub fn valid_app_id(id: &str) -> bool {
    (15..=21).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

struct Worker {
    app_id: Option<String>,
    client: Option<DiscordIpcClient>,
    wanted: Option<Presence>,
    sent: Option<Presence>,
    next_try: Instant,
    /// A failed connection was already logged for this outage.
    logged: bool,
    status: Arc<AtomicU8>,
}

impl Worker {
    fn new(status: Arc<AtomicU8>) -> Self {
        Self {
            app_id: None,
            client: None,
            wanted: None,
            sent: None,
            next_try: Instant::now(),
            logged: false,
            status,
        }
    }

    fn run(mut self, rx: &Receiver<Msg>) {
        loop {
            match rx.recv_timeout(RETRY) {
                Ok(msg) => {
                    self.handle(msg);
                    // Several quick updates (seek, skip) only send the last one.
                    while let Ok(msg) = rx.try_recv() {
                        self.handle(msg);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.sync();
        }
        self.disconnect();
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Configure(id) => {
                let id = id.filter(|id| valid_app_id(id));
                if id != self.app_id {
                    self.disconnect();
                    self.app_id = id;
                    self.next_try = Instant::now();
                    self.logged = false;
                }
            }
            Msg::Set(p) => self.wanted = p,
        }
    }

    fn set_status(&self, status: Status) {
        self.status.store(status as u8, Ordering::Relaxed);
    }

    fn disconnect(&mut self) {
        if let Some(mut client) = self.client.take() {
            let _ = client.clear_activity();
            let _ = client.close();
        }
        self.sent = None;
        self.set_status(Status::Off);
    }

    fn sync(&mut self) {
        let Some(app_id) = self.app_id.clone() else {
            self.set_status(Status::Off);
            return;
        };
        if self.client.is_none() {
            if Instant::now() < self.next_try {
                return;
            }
            let mut client = DiscordIpcClient::new(&app_id);
            match client.connect() {
                Ok(()) => {
                    tracing::info!("connected to Discord");
                    self.client = Some(client);
                    self.sent = None;
                    self.logged = false;
                    self.set_status(Status::Connected);
                }
                Err(e) => {
                    if !self.logged {
                        tracing::debug!("Discord not available: {e}");
                        self.logged = true;
                    }
                    self.next_try = Instant::now() + RETRY;
                    self.set_status(Status::Waiting);
                    return;
                }
            }
        }
        if self.wanted == self.sent {
            return;
        }
        let Some(client) = self.client.as_mut() else {
            return;
        };
        let result = match &self.wanted {
            Some(p) => client.set_activity(activity(p)),
            None => client.clear_activity(),
        };
        match result {
            Ok(()) => self.sent.clone_from(&self.wanted),
            Err(e) => {
                // Discord was closed: reconnect on the next retry.
                tracing::debug!("Discord connection lost: {e}");
                self.client = None;
                self.sent = None;
                self.next_try = Instant::now() + RETRY;
                self.set_status(Status::Waiting);
            }
        }
    }
}

/// Fits a text to Discord's 2–128 character limits.
fn fit(text: &str) -> String {
    let text = text.trim();
    let count = text.chars().count();
    if count > MAX_TEXT {
        let mut out: String = text.chars().take(MAX_TEXT - 1).collect();
        out.push('…');
        out
    } else if count < 2 {
        // A braille blank pads without showing anything.
        format!("{text}\u{2800}\u{2800}")
    } else {
        text.to_owned()
    }
}

/// The activity Discord shows for `p`.
pub fn activity(p: &Presence) -> Activity<'static> {
    let mut a = Activity::new()
        .activity_type(ActivityType::Listening)
        .status_display_type(StatusDisplayType::Details)
        .details(fit(&p.title));
    if let Some(link) = &p.link {
        a = a.details_url(link.clone());
    }
    if !p.artist.trim().is_empty() {
        a = a.state(fit(&p.artist));
    }
    let mut assets = Assets::new();
    let mut has_assets = false;
    if let Some(url) = p
        .cover_url
        .as_ref()
        .filter(|u| u.starts_with("https://") && u.len() <= MAX_IMAGE_URL)
    {
        assets = assets.large_image(url.clone());
        has_assets = true;
        if let Some(album) = p.album.as_deref().filter(|a| !a.trim().is_empty()) {
            assets = assets.large_text(fit(album));
        }
    }
    if has_assets {
        a = a.assets(assets);
    }
    let start = p.started_at_ms / 1000;
    let mut ts = Timestamps::new().start(start);
    if let Some(d) = p.duration_ms.filter(|d| *d > 0) {
        ts = ts.end((p.started_at_ms + d as i64) / 1000);
    }
    a.timestamps(ts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn presence() -> Presence {
        Presence {
            title: "Bohemian Rhapsody".into(),
            artist: "Queen".into(),
            album: Some("A Night at the Opera".into()),
            cover_url: Some("https://lh3.googleusercontent.com/abc=w544-h544".into()),
            link: Some("https://music.youtube.com/watch?v=fJ9rUzIMcZQ".into()),
            started_at_ms: 1_789_948_800_000,
            duration_ms: Some(354_000),
        }
    }

    fn json(p: &Presence) -> serde_json::Value {
        serde_json::to_value(activity(p)).unwrap()
    }

    #[test]
    fn shows_song_artist_cover_and_time_left() {
        let v = json(&presence());
        assert_eq!(v["type"], 2, "listening");
        assert_eq!(v["details"], "Bohemian Rhapsody");
        assert_eq!(v["state"], "Queen");
        assert_eq!(
            v["details_url"],
            "https://music.youtube.com/watch?v=fJ9rUzIMcZQ"
        );
        assert_eq!(
            v["assets"]["large_image"],
            "https://lh3.googleusercontent.com/abc=w544-h544"
        );
        assert_eq!(v["assets"]["large_text"], "A Night at the Opera");
        assert_eq!(v["timestamps"]["start"], 1_789_948_800);
        assert_eq!(v["timestamps"]["end"], 1_789_948_800 + 354);
    }

    #[test]
    fn skips_private_covers_and_unknown_durations() {
        let mut p = presence();
        p.cover_url = Some("file:///C:/cover.jpg".into());
        p.duration_ms = None;
        p.link = None;
        let v = json(&p);
        assert!(v.get("assets").is_none());
        assert!(v.get("details_url").is_none());
        assert!(v["timestamps"].get("end").is_none());
    }

    #[test]
    fn texts_fit_discord_limits() {
        assert_eq!(fit("A").chars().count(), 3);
        let long = "x".repeat(300);
        let fitted = fit(&long);
        assert_eq!(fitted.chars().count(), MAX_TEXT);
        assert!(fitted.ends_with('…'));
        assert_eq!(fit("  Queen "), "Queen");
    }

    #[test]
    fn app_ids_are_snowflakes() {
        assert!(valid_app_id("1234567890123456789"));
        assert!(!valid_app_id("12345"));
        assert!(!valid_app_id("abc4567890123456789"));
        assert!(!valid_app_id(""));
    }
}
