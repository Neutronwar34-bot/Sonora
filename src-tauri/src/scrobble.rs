//! Scrobbling (docs/specs/integrations.md): "now playing" when a track starts
//! and a listen when it qualifies, for every connected service. Listens go
//! through a persistent queue and are sent in batches, so nothing is lost
//! offline; a background loop retries every minute.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sonora_common::cache::unix_now;
use sonora_common::settings::AccountSettings;
use sonora_common::{Track, TrackKind};
use sonora_integrations::scrobble::{
    self as sc, LASTFM_BATCH, LISTENBRAINZ_BATCH, LastFmApp, Listen, ListenKind, SubmitError,
};
use sonora_library::Database;
use specta::Type;
use tauri::{AppHandle, Manager};
use tokio::sync::Notify;

use crate::secrets;
use crate::state::AppState;

const FLUSH_EVERY: Duration = Duration::from_secs(60);
/// A listen that failed this many times is dropped.
const MAX_ATTEMPTS: i64 = 20;
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum ScrobbleService {
    Lastfm,
    Listenbrainz,
}

impl ScrobbleService {
    pub const ALL: [Self; 2] = [Self::Lastfm, Self::Listenbrainz];

    pub fn key(self) -> &'static str {
        match self {
            Self::Lastfm => "lastfm",
            Self::Listenbrainz => "listenbrainz",
        }
    }
}

/// Credentials of a connected service.
enum Creds {
    LastFm { app: LastFmApp, session: String },
    ListenBrainz { token: String },
}

/// The listen as the services should see it: main artist, clean title.
pub fn listen_for(track: &Track, started_at: i64) -> Option<Listen> {
    let artist = track.artists.first()?.name.clone();
    Some(Listen {
        artist,
        track: crate::lyrics::search_title(track),
        album: track
            .album
            .as_ref()
            .filter(|_| track.kind == TrackKind::Song)
            .map(|a| a.title.clone()),
        duration_s: track.duration_ms.map(|ms| ((ms + 500) / 1000) as u32),
        started_at,
        video_id: track.video_id.clone(),
    })
}

pub struct Scrobbler {
    app: AppHandle,
    wake: Notify,
    /// Last.fm auth in progress: the app and the token the user is approving.
    pending_auth: Mutex<Option<(LastFmApp, String)>>,
}

impl Scrobbler {
    pub fn new(app: AppHandle) -> Arc<Self> {
        Arc::new(Self {
            app,
            wake: Notify::new(),
            pending_auth: Mutex::default(),
        })
    }

    fn accounts(&self) -> (AccountSettings, bool) {
        let state = self.app.state::<AppState>();
        state.settings.lock().map_or_else(
            |_| (AccountSettings::default(), true),
            |s| (s.accounts.clone(), s.storage.offline_mode),
        )
    }

    fn creds(accounts: &AccountSettings, service: ScrobbleService) -> Option<Creds> {
        match service {
            ScrobbleService::Lastfm => {
                accounts.lastfm_user.as_ref()?;
                Some(Creds::LastFm {
                    app: LastFmApp {
                        api_key: accounts.lastfm_api_key.clone(),
                        secret: secrets::get(secrets::LASTFM_SECRET)?,
                    },
                    session: secrets::get(secrets::LASTFM_SESSION)?,
                })
            }
            ScrobbleService::Listenbrainz => {
                accounts.listenbrainz_user.as_ref()?;
                Some(Creds::ListenBrainz {
                    token: secrets::get(secrets::LISTENBRAINZ_TOKEN)?,
                })
            }
        }
    }

    /// Services that should receive listens right now.
    fn active(&self) -> Vec<ScrobbleService> {
        let (accounts, _) = self.accounts();
        if !accounts.scrobbling {
            return Vec::new();
        }
        ScrobbleService::ALL
            .into_iter()
            .filter(|s| match s {
                ScrobbleService::Lastfm => accounts.lastfm_user.is_some(),
                ScrobbleService::Listenbrainz => accounts.listenbrainz_user.is_some(),
            })
            .collect()
    }

    async fn database(&self) -> Option<Arc<Database>> {
        self.app.state::<AppState>().db().await.ok()
    }

    /// Starts the retry loop.
    pub fn start(self: &Arc<Self>) {
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::select! {
                    () = this.wake.notified() => {}
                    () = tokio::time::sleep(FLUSH_EVERY) => {}
                }
                this.flush().await;
            }
        });
    }

    /// A track started: tell the services (best effort, never queued).
    pub fn now_playing(self: &Arc<Self>, track: &Track) {
        let services = self.active();
        let (accounts, offline) = self.accounts();
        if services.is_empty() || offline {
            return;
        }
        let Some(listen) = listen_for(track, unix_now()) else {
            return;
        };
        tauri::async_runtime::spawn(async move {
            let Ok(http) = sonora_common::http::shared() else {
                return;
            };
            for s in services {
                let result = match Self::creds(&accounts, s) {
                    Some(Creds::LastFm { app, session }) => {
                        app.now_playing(http, &session, &listen).await
                    }
                    Some(Creds::ListenBrainz { token }) => {
                        sc::listenbrainz_submit(
                            http,
                            &token,
                            ListenKind::PlayingNow,
                            std::slice::from_ref(&listen),
                            VERSION,
                        )
                        .await
                    }
                    None => continue,
                };
                if let Err(e) = result {
                    tracing::debug!(service = s.key(), "now playing not sent: {e}");
                }
            }
        });
    }

    /// A track finished (or was left): queue a listen if it qualifies.
    pub fn listened(self: &Arc<Self>, track: &Track, played_ms: u64, duration_ms: u64) {
        let duration = track.duration_ms.filter(|d| *d > 0).unwrap_or(duration_ms);
        if !sc::should_scrobble(duration, played_ms) {
            return;
        }
        let services = self.active();
        if services.is_empty() {
            return;
        }
        let started = unix_now() - (played_ms / 1000) as i64;
        let Some(payload) = listen_for(track, started).and_then(|l| serde_json::to_string(&l).ok())
        else {
            return;
        };
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            let Some(db) = this.database().await else {
                return;
            };
            let queued = db
                .write(move |c| {
                    for s in services {
                        sonora_library::scrobbles::push(c, s.key(), &payload)?;
                    }
                    Ok(())
                })
                .await;
            if let Err(e) = queued {
                tracing::warn!("cannot queue listen: {e}");
            }
            this.wake.notify_one();
        });
    }

    /// Sends what's queued, service by service, until done or a failure.
    pub async fn flush(&self) {
        let (accounts, offline) = self.accounts();
        if offline || !accounts.scrobbling {
            return;
        }
        let Some(db) = self.database().await else {
            return;
        };
        let Ok(http) = sonora_common::http::shared() else {
            return;
        };
        if let Err(e) = db.write(|c| sonora_library::scrobbles::purge_old(c)).await {
            tracing::debug!("scrobble purge failed: {e}");
        }
        for s in ScrobbleService::ALL {
            let Some(creds) = Self::creds(&accounts, s) else {
                continue;
            };
            let batch = match s {
                ScrobbleService::Lastfm => LASTFM_BATCH,
                ScrobbleService::Listenbrainz => LISTENBRAINZ_BATCH,
            };
            loop {
                let Ok(items) =
                    db.read(move |c| sonora_library::scrobbles::pending(c, s.key(), batch))
                else {
                    break;
                };
                if items.is_empty() {
                    break;
                }
                let ids: Vec<i64> = items.iter().map(|q| q.id).collect();
                let listens: Vec<Listen> = items
                    .iter()
                    .filter_map(|q| serde_json::from_str(&q.payload).ok())
                    .collect();
                let result = match &creds {
                    Creds::LastFm { app, session } => app.scrobble(http, session, &listens).await,
                    Creds::ListenBrainz { token } => {
                        let kind = if listens.len() == 1 {
                            ListenKind::Single
                        } else {
                            ListenKind::Import
                        };
                        sc::listenbrainz_submit(http, token, kind, &listens, VERSION).await
                    }
                };
                match result {
                    // Rejected data won't get better: drop it too.
                    Ok(()) | Err(SubmitError::Rejected(_)) => {
                        if let Err(SubmitError::Rejected(m)) = &result {
                            tracing::warn!(service = s.key(), "listens rejected: {m}");
                        }
                        let _ = db
                            .write(move |c| sonora_library::scrobbles::remove(c, &ids))
                            .await;
                    }
                    Err(e) => {
                        tracing::info!(service = s.key(), "scrobbles kept for later: {e}");
                        let msg = e.to_string();
                        let _ = db
                            .write(move |c| {
                                sonora_library::scrobbles::failed(c, &ids, &msg, MAX_ATTEMPTS)
                            })
                            .await;
                        break;
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------ connecting

    /// Last.fm step 1: returns the page where the user approves Sonora.
    pub async fn lastfm_begin(&self, api_key: String, secret: String) -> Result<String, String> {
        let http = sonora_common::http::shared().map_err(|e| e.to_string())?;
        let app = LastFmApp {
            api_key: api_key.trim().to_owned(),
            secret: secret.trim().to_owned(),
        };
        let token = app.get_token(http).await.map_err(|e| e.to_string())?;
        let url = app.auth_url(&token);
        if let Ok(mut p) = self.pending_auth.lock() {
            *p = Some((app, token));
        }
        Ok(url)
    }

    /// Last.fm step 2 (after approval): stores the session; returns the user.
    pub async fn lastfm_finish(&self) -> Result<(String, String), String> {
        let pending = self.pending_auth.lock().ok().and_then(|p| p.clone());
        let Some((app, token)) = pending else {
            return Err("no Last.fm authorization in progress".into());
        };
        let http = sonora_common::http::shared().map_err(|e| e.to_string())?;
        let (session, user) = app
            .get_session(http, &token)
            .await
            .map_err(|e| e.to_string())?;
        secrets::set(secrets::LASTFM_SECRET, &app.secret).map_err(|e| e.message)?;
        secrets::set(secrets::LASTFM_SESSION, &session).map_err(|e| e.message)?;
        if let Ok(mut p) = self.pending_auth.lock() {
            *p = None;
        }
        Ok((app.api_key, user))
    }

    /// Checks and stores a ListenBrainz token; returns the user.
    pub async fn listenbrainz_connect(&self, token: &str) -> Result<String, String> {
        let http = sonora_common::http::shared().map_err(|e| e.to_string())?;
        let token = token.trim();
        let user = sc::listenbrainz_validate(http, token)
            .await
            .map_err(|e| e.to_string())?;
        secrets::set(secrets::LISTENBRAINZ_TOKEN, token).map_err(|e| e.message)?;
        Ok(user)
    }

    /// Forgets the credentials and the queued listens of `service`.
    pub async fn disconnect(&self, service: ScrobbleService) {
        match service {
            ScrobbleService::Lastfm => {
                secrets::delete(secrets::LASTFM_SESSION);
                secrets::delete(secrets::LASTFM_SECRET);
            }
            ScrobbleService::Listenbrainz => secrets::delete(secrets::LISTENBRAINZ_TOKEN),
        }
        if let Some(db) = self.database().await {
            let _ = db
                .write(move |c| sonora_library::scrobbles::clear(c, service.key()))
                .await;
        }
    }

    pub async fn pending_count(&self, service: ScrobbleService) -> u32 {
        let Some(db) = self.database().await else {
            return 0;
        };
        db.read(move |c| sonora_library::scrobbles::count(c, service.key()))
            .map_or(0, |n| n as u32)
    }
}

#[cfg(test)]
mod tests {
    use sonora_common::{AlbumRef, ArtistRef};

    use super::*;

    #[test]
    fn listens_use_the_main_artist_and_clean_titles() {
        let mut t = Track {
            video_id: "v".into(),
            title: "Daft Punk - Get Lucky (Official Video)".into(),
            artists: vec![
                ArtistRef {
                    id: None,
                    name: "Daft Punk".into(),
                },
                ArtistRef {
                    id: None,
                    name: "Pharrell Williams".into(),
                },
            ],
            album: Some(AlbumRef {
                id: None,
                title: "Random Access Memories".into(),
            }),
            duration_ms: Some(248_400),
            thumbnail: None,
            explicit: false,
            kind: TrackKind::Video,
            year: None,
        };
        let l = listen_for(&t, 100).unwrap();
        assert_eq!(
            (l.artist.as_str(), l.track.as_str()),
            ("Daft Punk", "Get Lucky")
        );
        assert_eq!(
            (l.album, l.duration_s, l.started_at),
            (None, Some(248), 100)
        );
        t.kind = TrackKind::Song;
        assert_eq!(
            listen_for(&t, 0).unwrap().album.as_deref(),
            Some("Random Access Memories")
        );
        t.artists.clear();
        assert!(listen_for(&t, 0).is_none());
    }
}
