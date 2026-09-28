//! Music services we sync with (docs/specs/sync.md, "Proveedores"): the
//! common trait and the shapes of their playlists and tracks.

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use sonora_common::{Track, TrackKind};
use specta::Type;

/// A boxed future, so providers can be used as `dyn MusicProvider`.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ProviderId {
    /// YouTube Music through its web API, with the user's session.
    YtmInternal,
    /// The official YouTube Data API v3 (OAuth, daily quota).
    YoutubeDataApi,
    Spotify,
}

impl ProviderId {
    /// Name used in the database (`sync_jobs.provider`, `sync_matches`).
    pub fn key(self) -> &'static str {
        match self {
            Self::YtmInternal => "ytm",
            Self::YoutubeDataApi => "youtube",
            Self::Spotify => "spotify",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "ytm" => Some(Self::YtmInternal),
            "youtube" => Some(Self::YoutubeDataApi),
            "spotify" => Some(Self::Spotify),
            _ => None,
        }
    }
}

/// Source name for local (Sonora) tracks in `sync_matches`.
pub const LOCAL_PROVIDER: &str = "sonora";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RemotePlaylist {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub track_count: Option<u32>,
    pub thumbnail: Option<String>,
    pub owner: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RemoteKind {
    /// A studio recording ("song" on YouTube Music, any track on Spotify).
    Song,
    /// A video (music video or user upload).
    Video,
}

/// A track on another service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct RemoteTrack {
    /// Id on that service (video id, Spotify track id…).
    pub id: String,
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub isrc: Option<String>,
    pub kind: RemoteKind,
    pub thumbnail: Option<String>,
}

impl RemoteTrack {
    /// The same data as a remote track (for exports, where Sonora is the source).
    pub fn from_track(t: &Track) -> Self {
        Self {
            id: t.video_id.clone(),
            title: t.title.clone(),
            artists: t.artists.iter().map(|a| a.name.clone()).collect(),
            album: t.album.as_ref().map(|a| a.title.clone()),
            duration_ms: t.duration_ms,
            isrc: None,
            kind: if t.kind == TrackKind::Video {
                RemoteKind::Video
            } else {
                RemoteKind::Song
            },
            thumbnail: t.thumbnail.as_ref().map(|th| th.url.clone()),
        }
    }
}

/// What we search for on the target service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackQuery {
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub isrc: Option<String>,
}

/// Estimated use of a daily quota (YouTube Data API).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct QuotaStatus {
    pub used: u32,
    pub limit: u32,
    /// Unix seconds of the next reset.
    pub resets_at: i64,
}

impl QuotaStatus {
    pub fn remaining(&self) -> u32 {
        self.limit.saturating_sub(self.used)
    }
}

/// Errors a provider can report; jobs pause on quota and rate limits.
#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("not signed in")]
    NotSignedIn,
    #[error("daily quota used up")]
    QuotaExceeded,
    #[error("rate limited, retry in {0} s")]
    RateLimited(u64),
    #[error("the service refused the request ({0})")]
    Forbidden(String),
    #[error("{0}")]
    Other(String),
}

pub type ProviderResult<T> = std::result::Result<T, ProviderError>;

/// One service: read playlists, search candidates, write playlists.
pub trait MusicProvider: Send + Sync {
    fn id(&self) -> ProviderId;
    fn list_playlists(&self) -> BoxFuture<'_, ProviderResult<Vec<RemotePlaylist>>>;
    fn get_playlist_tracks<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFuture<'a, ProviderResult<Vec<RemoteTrack>>>;
    fn search_tracks<'a>(
        &'a self,
        query: &'a TrackQuery,
        limit: usize,
    ) -> BoxFuture<'a, ProviderResult<Vec<RemoteTrack>>>;
    fn create_playlist<'a>(
        &'a self,
        name: &'a str,
        description: &'a str,
        public: bool,
    ) -> BoxFuture<'a, ProviderResult<String>>;
    fn add_tracks<'a>(
        &'a self,
        playlist_id: &'a str,
        ids: &'a [String],
    ) -> BoxFuture<'a, ProviderResult<()>>;
    fn quota(&self) -> Option<QuotaStatus> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_keys_round_trip() {
        for p in [
            ProviderId::YtmInternal,
            ProviderId::YoutubeDataApi,
            ProviderId::Spotify,
        ] {
            assert_eq!(ProviderId::from_key(p.key()), Some(p));
        }
        assert_eq!(ProviderId::from_key("sonora"), None);
    }
}
