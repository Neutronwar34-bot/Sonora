//! YouTube Music as a sync provider (docs/specs/sync.md, "YouTube Music
//! interno"): the user's session, no formal quota, at most one write per
//! second in batches of up to 50 tracks.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use sonora_ytm::search::SearchFilter;
use sonora_ytm::{Error as YtmError, Privacy, Ytm};

use crate::provider::{
    BoxFuture, MusicProvider, ProviderError, ProviderId, ProviderResult, RemotePlaylist,
    RemoteTrack, TrackQuery,
};

/// Most tracks read from one playlist.
const MAX_PLAYLIST_TRACKS: usize = 5_000;
/// Tracks per `edit_playlist` request.
pub const WRITE_BATCH: usize = 50;
/// Minimum time between two writes.
const WRITE_INTERVAL: Duration = Duration::from_secs(1);

pub struct YtmProvider {
    ytm: Ytm,
    last_write: Mutex<Option<Instant>>,
}

impl YtmProvider {
    pub fn new(ytm: Ytm) -> Self {
        Self {
            ytm,
            last_write: Mutex::new(None),
        }
    }

    /// Waits so that writes are at least [`WRITE_INTERVAL`] apart.
    async fn pace_write(&self) {
        let wait = {
            let mut last = self
                .last_write
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let now = Instant::now();
            let wait = last
                .map(|t| WRITE_INTERVAL.saturating_sub(now.duration_since(t)))
                .unwrap_or_default();
            *last = Some(now + wait);
            wait
        };
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
}

fn map_err(e: YtmError) -> ProviderError {
    match e {
        YtmError::Auth(_) => ProviderError::NotSignedIn,
        YtmError::Status(429) => ProviderError::RateLimited(60),
        YtmError::Status(s @ (401 | 403)) => ProviderError::Forbidden(format!("HTTP {s}")),
        other => ProviderError::Other(other.to_string()),
    }
}

/// Search text for YouTube Music: artist and clean title.
fn search_query(query: &TrackQuery) -> String {
    crate::matcher::search_text(query)
}

impl MusicProvider for YtmProvider {
    fn id(&self) -> ProviderId {
        ProviderId::YtmInternal
    }

    fn list_playlists(&self) -> BoxFuture<'_, ProviderResult<Vec<RemotePlaylist>>> {
        Box::pin(async move {
            let lists = self.ytm.get_library_playlists().await.map_err(map_err)?;
            let mut out = vec![RemotePlaylist {
                id: "LM".into(),
                title: "Liked music".into(),
                description: None,
                track_count: None,
                thumbnail: None,
                owner: None,
            }];
            out.extend(lists.into_iter().map(|p| RemotePlaylist {
                id: p.id,
                title: p.title,
                description: None,
                track_count: p.track_count,
                thumbnail: p.thumbnail.map(|t| t.url),
                owner: p.author,
            }));
            Ok(out)
        })
    }

    fn get_playlist_tracks<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFuture<'a, ProviderResult<Vec<RemoteTrack>>> {
        Box::pin(async move {
            let playlist = self
                .ytm
                .get_playlist_all(id, MAX_PLAYLIST_TRACKS)
                .await
                .map_err(map_err)?;
            Ok(playlist
                .tracks
                .iter()
                .map(RemoteTrack::from_track)
                .collect())
        })
    }

    fn search_tracks<'a>(
        &'a self,
        query: &'a TrackQuery,
        limit: usize,
    ) -> BoxFuture<'a, ProviderResult<Vec<RemoteTrack>>> {
        Box::pin(async move {
            let text = search_query(query);
            // Songs first; videos as a second option (the matcher prefers songs).
            let mut out = Vec::new();
            for (filter, n) in [
                (SearchFilter::Songs, limit),
                (SearchFilter::Videos, limit.div_ceil(2)),
            ] {
                let page = self
                    .ytm
                    .search(&text, Some(filter), None)
                    .await
                    .map_err(map_err)?;
                out.extend(
                    page.items
                        .iter()
                        .filter_map(|i| match i {
                            sonora_common::ShelfItem::Track(t) => Some(RemoteTrack::from_track(t)),
                            _ => None,
                        })
                        .take(n),
                );
            }
            Ok(out)
        })
    }

    fn create_playlist<'a>(
        &'a self,
        name: &'a str,
        description: &'a str,
        public: bool,
    ) -> BoxFuture<'a, ProviderResult<String>> {
        Box::pin(async move {
            self.pace_write().await;
            let privacy = if public {
                Privacy::Public
            } else {
                Privacy::Private
            };
            self.ytm
                .create_playlist(name, description, privacy, &[])
                .await
                .map_err(map_err)
        })
    }

    fn add_tracks<'a>(
        &'a self,
        playlist_id: &'a str,
        ids: &'a [String],
    ) -> BoxFuture<'a, ProviderResult<()>> {
        Box::pin(async move {
            for batch in ids.chunks(WRITE_BATCH) {
                self.pace_write().await;
                self.ytm
                    .add_playlist_items(playlist_id, batch)
                    .await
                    .map_err(map_err)?;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offline_ytm() -> Ytm {
        let cfg = sonora_ytm::config::ClientsFile::bundled().unwrap().music;
        let client = sonora_ytm::InnertubeClient::new(
            reqwest::Client::new(),
            cfg,
            sonora_ytm::Locale::default(),
        );
        Ytm::new(client, None)
    }

    #[tokio::test(start_paused = true)]
    async fn writes_are_at_least_a_second_apart() {
        let provider = YtmProvider::new(offline_ytm());
        let start = tokio::time::Instant::now();
        for _ in 0..3 {
            provider.pace_write().await;
        }
        // The first write goes at once, the next two wait a second each.
        assert!(
            start.elapsed() >= Duration::from_secs(2),
            "{:?}",
            start.elapsed()
        );
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn errors_map_to_provider_errors() {
        assert!(matches!(
            map_err(YtmError::Auth("x".into())),
            ProviderError::NotSignedIn
        ));
        assert!(matches!(
            map_err(YtmError::Status(429)),
            ProviderError::RateLimited(_)
        ));
        assert!(matches!(
            map_err(YtmError::Status(403)),
            ProviderError::Forbidden(_)
        ));
        assert!(matches!(
            map_err(YtmError::Exhausted),
            ProviderError::Other(_)
        ));
    }

    /// Real network, no session: `cargo test -p sonora-sync -- --ignored`.
    #[tokio::test]
    #[ignore = "network"]
    async fn real_search_finds_the_recording() {
        use crate::matcher::{Decision, Song, decide, query_for, rank};
        let provider = YtmProvider::new(offline_ytm());
        let source = Song {
            title: "Bohemian Rhapsody - Remastered 2011".into(),
            artists: vec!["Queen".into()],
            album: Some("A Night At The Opera (2011 Remaster)".into()),
            duration_ms: Some(354_000),
            is_video: false,
        };
        let found = provider
            .search_tracks(&query_for(&source, None), 5)
            .await
            .unwrap();
        let songs: Vec<Song> = found.iter().map(Song::from).collect();
        let ranked = rank(&source, &songs);
        let Decision::Auto(best) = decide(&ranked) else {
            panic!("no automatic match: {found:#?} {ranked:?}");
        };
        let pick = &found[best.index];
        assert!(pick.title.contains("Bohemian Rhapsody"), "{pick:?}");
        assert_eq!(pick.kind, crate::provider::RemoteKind::Song, "{pick:?}");
    }
}
