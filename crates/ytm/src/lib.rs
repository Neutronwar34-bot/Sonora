//! YouTube Music catalog client over Innertube (see `docs/specs/yt-client.md`).

pub mod auth;
pub mod browse;
pub mod client;
pub mod config;
pub mod nav;
pub mod parse;
pub mod search;
pub mod watch;

use std::collections::HashSet;
use std::future::Future;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use sonora_common::cache::{KvCache, unix_now};
use sonora_common::{Album, AlbumSummary, Artist, BrowseLink, Playlist, WatchSeed};

pub use browse::{HomePage, HomeShelf, MoodCategory, MoodSection, PlaylistPage};
pub use client::{InnertubeClient, Locale};
pub use search::{SearchFilter, SearchPage, Suggestions};
pub use watch::WatchPlaylist;

/// Errors produced by this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Common(#[from] sonora_common::Error),
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("YouTube Music answered HTTP {0}")]
    Status(u16),
    #[error("YouTube Music kept failing after retries")]
    Exhausted,
    #[error("invalid client config: {0}")]
    Config(String),
    /// Missing or rejected YouTube Music session.
    #[error("session: {0}")]
    Auth(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Cache lifetimes (seconds) from the spec.
pub mod ttl {
    pub const SEARCH: i64 = 10 * 60;
    pub const ARTIST: i64 = 24 * 3600;
    pub const ALBUM: i64 = 24 * 3600;
    pub const PLAYLIST: i64 = 6 * 3600;
    pub const HOME: i64 = 3600;
    pub const CHARTS: i64 = 6 * 3600;
    pub const NEW_RELEASES: i64 = 6 * 3600;
    pub const MOODS: i64 = 24 * 3600;
}

/// Catalog facade: Innertube client plus the response cache.
#[derive(Clone)]
pub struct Ytm {
    client: Arc<InnertubeClient>,
    cache: Option<Arc<dyn KvCache>>,
    refreshing: Arc<Mutex<HashSet<String>>>,
}

impl Ytm {
    pub fn new(client: InnertubeClient, cache: Option<Arc<dyn KvCache>>) -> Self {
        Self {
            client: Arc::new(client.with_visitor_store(cache.clone())),
            cache,
            refreshing: Arc::default(),
        }
    }

    pub fn client(&self) -> &InnertubeClient {
        &self.client
    }

    /// Stale-while-revalidate: fresh hits return immediately; stale hits return
    /// the cached value and refresh it in the background; misses fetch and store.
    async fn cached<T, F, Fut>(&self, key: String, ttl_s: i64, fetch: F) -> Result<T>
    where
        T: Serialize + DeserializeOwned + Send + 'static,
        F: Fn(Arc<InnertubeClient>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<T>> + Send + 'static,
    {
        let Some(cache) = self.cache.clone() else {
            return fetch(self.client.clone()).await;
        };
        if let Some(entry) = cache.get(&key)
            && let Ok(value) = serde_json::from_slice::<T>(&entry.value)
        {
            if !entry.is_fresh(unix_now()) {
                self.refresh_in_background(key, ttl_s, cache, fetch);
            }
            return Ok(value);
        }
        let value = fetch(self.client.clone()).await?;
        store(cache.as_ref(), &key, &value, ttl_s);
        Ok(value)
    }

    fn refresh_in_background<T, F, Fut>(
        &self,
        key: String,
        ttl_s: i64,
        cache: Arc<dyn KvCache>,
        fetch: F,
    ) where
        T: Serialize + Send + 'static,
        F: Fn(Arc<InnertubeClient>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<T>> + Send + 'static,
    {
        let Ok(mut inflight) = self.refreshing.lock() else {
            return;
        };
        if !inflight.insert(key.clone()) {
            return;
        }
        drop(inflight);
        let client = self.client.clone();
        let refreshing = self.refreshing.clone();
        tokio::spawn(async move {
            match fetch(client).await {
                Ok(value) => store(cache.as_ref(), &key, &value, ttl_s),
                Err(e) => tracing::debug!(key, "background refresh failed: {e}"),
            }
            if let Ok(mut set) = refreshing.lock() {
                set.remove(&key);
            }
        });
    }

    /// Searches the catalog. With `continuation`, fetches the next page of a
    /// filtered search (continuations are not cached).
    pub async fn search(
        &self,
        query: &str,
        filter: Option<SearchFilter>,
        continuation: Option<&str>,
    ) -> Result<SearchPage> {
        let query = query.trim().to_owned();
        let mut body = json!({ "query": query });
        if let Some(f) = filter {
            body["params"] = json!(f.params());
        }
        if let Some(token) = continuation {
            let q = format!("&ctoken={token}&continuation={token}&type=next");
            let json = self.client.post("search", body, &q).await?;
            return Ok(search::parse_search_continuation(&json));
        }
        let locale = self.client.locale();
        let key = search::cache_key(&query, filter, &locale.hl, &locale.gl);
        self.cached(key, ttl::SEARCH, move |client| {
            let body = body.clone();
            async move {
                let json = client.post("search", body, "").await?;
                Ok(search::parse_search(&json, filter.is_some()))
            }
        })
        .await
    }

    /// Autocomplete for the search box (not cached: it runs per keystroke with debounce).
    pub async fn suggestions(&self, input: &str) -> Result<Suggestions> {
        let json = self
            .client
            .post(
                "music/get_search_suggestions",
                json!({ "input": input }),
                "",
            )
            .await?;
        Ok(search::parse_suggestions(&json))
    }
}

/// `params` that turn a watch playlist into a radio (from ytmusicapi).
const RADIO_PARAMS: &str = "wAEB";

impl Ytm {
    fn locale_key(&self, kind: &str, id: &str) -> String {
        let l = self.client.locale();
        // Signed-in answers are personal: never mixed with anonymous ones.
        let who = if self.client.has_session() {
            "auth:"
        } else {
            ""
        };
        format!("{who}{kind}:{}:{}:{id}", l.hl, l.gl)
    }

    async fn browse(
        client: &InnertubeClient,
        body: serde_json::Value,
    ) -> Result<serde_json::Value> {
        client.post("browse", body, "").await
    }

    /// Artist page: top songs, albums, singles, videos, playlists and related artists.
    pub async fn get_artist(&self, id: &str) -> Result<Artist> {
        let id = id.to_owned();
        let key = self.locale_key("artist", &id);
        self.cached(key, ttl::ARTIST, move |client| {
            let id = id.clone();
            async move {
                let json = Self::browse(&client, json!({ "browseId": id })).await?;
                Ok(browse::parse_artist(&json, &id))
            }
        })
        .await
    }

    /// Full album or singles list behind an artist page link.
    pub async fn get_artist_albums(&self, link: &BrowseLink) -> Result<Vec<AlbumSummary>> {
        let link = link.clone();
        let key = self.locale_key(
            "discography",
            &format!(
                "{}:{}",
                link.browse_id,
                link.params.as_deref().unwrap_or("")
            ),
        );
        self.cached(key, ttl::ARTIST, move |client| {
            let link = link.clone();
            async move {
                let mut body = json!({ "browseId": link.browse_id });
                if let Some(p) = &link.params {
                    body["params"] = json!(p);
                }
                let json = Self::browse(&client, body).await?;
                Ok(browse::parse_discography(&json))
            }
        })
        .await
    }

    /// Album page with all its tracks.
    pub async fn get_album(&self, id: &str) -> Result<Album> {
        let id = id.to_owned();
        let key = self.locale_key("album", &id);
        self.cached(key, ttl::ALBUM, move |client| {
            let id = id.clone();
            async move {
                let json = Self::browse(&client, json!({ "browseId": id })).await?;
                Ok(browse::parse_album(&json, &id))
            }
        })
        .await
    }

    /// First page of a playlist (≈100 tracks); follow `continuation` with
    /// [`Ytm::get_playlist_continuation`].
    pub async fn get_playlist(&self, id: &str) -> Result<Playlist> {
        let id = id.strip_prefix("VL").unwrap_or(id).to_owned();
        let key = self.locale_key("playlist", &id);
        self.cached(key, ttl::PLAYLIST, move |client| {
            let id = id.clone();
            async move {
                let body = json!({ "browseId": format!("VL{id}") });
                let json = Self::browse(&client, body).await?;
                Ok(browse::parse_playlist(&json, &id))
            }
        })
        .await
    }

    /// Next page of a playlist (not cached).
    pub async fn get_playlist_continuation(&self, token: &str) -> Result<PlaylistPage> {
        let json = Self::browse(&self.client, json!({ "continuation": token })).await?;
        Ok(browse::parse_playlist_continuation(&json))
    }

    /// "Up next" for a track or playlist. With `radio`, a radio seeded by the
    /// track (or playlist). Pass the previous page's `continuation` (with the
    /// same seed) for more tracks. Not cached: radios change on every request.
    pub async fn get_watch_playlist(
        &self,
        seed: &WatchSeed,
        radio: bool,
        continuation: Option<&str>,
    ) -> Result<WatchPlaylist> {
        let mut body = json!({
            "enablePersistentPlaylistPanel": true,
            "isAudioOnly": true,
            "tunerSettingValue": "AUTOMIX_SETTING_NORMAL",
        });
        if let Some(v) = &seed.video_id {
            body["videoId"] = json!(v);
        }
        let playlist = seed
            .playlist_id
            .as_deref()
            .map(|p| p.strip_prefix("VL").unwrap_or(p).to_owned())
            .or_else(|| {
                radio
                    .then(|| seed.video_id.as_ref().map(|v| format!("RDAMVM{v}")))
                    .flatten()
            });
        if let Some(p) = playlist {
            body["playlistId"] = json!(p);
        }
        if let Some(p) = seed.params.as_deref().or(radio.then_some(RADIO_PARAMS)) {
            body["params"] = json!(p);
        }
        match continuation {
            Some(token) => {
                let q = format!("&ctoken={token}&continuation={token}");
                let json = self.client.post("next", body, &q).await?;
                Ok(watch::parse_watch_continuation(&json))
            }
            None => {
                let json = self.client.post("next", body, "").await?;
                Ok(watch::parse_watch(&json))
            }
        }
    }
}

/// Who can see a playlist created by Sonora.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Privacy {
    Private,
    Unlisted,
    Public,
}

impl Privacy {
    fn as_str(self) -> &'static str {
        match self {
            Self::Private => "PRIVATE",
            Self::Unlisted => "UNLISTED",
            Self::Public => "PUBLIC",
        }
    }
}

/// Id of a playlist returned by `playlist/create`.
fn parse_created_playlist(json: &serde_json::Value) -> Option<String> {
    json.get("playlistId")?.as_str().map(str::to_owned)
}

/// `browse/edit_playlist` reports `STATUS_SUCCEEDED` when every action applied.
fn edit_succeeded(json: &serde_json::Value) -> bool {
    json.get("status").and_then(|s| s.as_str()) == Some("STATUS_SUCCEEDED")
}

/// A song rating (`like/*` endpoints).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rating {
    Like,
    Dislike,
    /// Neither (removes a like or dislike).
    Indifferent,
}

impl Ytm {
    fn require_session(&self) -> Result<()> {
        if self.client.has_session() {
            Ok(())
        } else {
            Err(Error::Auth("not signed in".into()))
        }
    }

    /// Name of the signed-in account (also checks that the session works).
    pub async fn account_name(&self) -> Result<String> {
        self.require_session()?;
        let json = self
            .client
            .post("account/account_menu", json!({}), "")
            .await?;
        nav::find_key(&json, "accountName")
            .and_then(|v| nav::runs_text(Some(v)))
            .ok_or_else(|| Error::Auth("YouTube Music did not recognize the session".into()))
    }

    /// First page of the liked songs (`VLLM`); follow `continuation` with
    /// [`Ytm::get_playlist_continuation`]. Not cached.
    pub async fn get_liked_songs(&self) -> Result<Playlist> {
        self.require_session()?;
        let json = Self::browse(&self.client, json!({ "browseId": "VLLM" })).await?;
        Ok(browse::parse_playlist(&json, "LM"))
    }

    /// Playlists in the user's library (without "Liked music"). Not cached.
    pub async fn get_library_playlists(&self) -> Result<Vec<sonora_common::PlaylistSummary>> {
        self.require_session()?;
        let json = Self::browse(
            &self.client,
            json!({ "browseId": "FEmusic_liked_playlists" }),
        )
        .await?;
        Ok(browse::parse_library_playlists(&json))
    }

    /// Artists the user subscribes to on YouTube Music. Not cached.
    pub async fn get_library_artists(&self) -> Result<Vec<sonora_common::ArtistSummary>> {
        self.require_session()?;
        let json = Self::browse(
            &self.client,
            json!({ "browseId": "FEmusic_library_corpus_artists" }),
        )
        .await?;
        Ok(browse::parse_library_artists(&json))
    }

    /// Likes, dislikes or clears the rating of a song.
    pub async fn rate_song(&self, video_id: &str, rating: Rating) -> Result<()> {
        self.require_session()?;
        let endpoint = match rating {
            Rating::Like => "like/like",
            Rating::Dislike => "like/dislike",
            Rating::Indifferent => "like/removelike",
        };
        self.client
            .post(endpoint, json!({ "target": { "videoId": video_id } }), "")
            .await
            .map(drop)
    }

    /// Creates a playlist in the user's library and returns its id (without "VL").
    /// `video_ids` may add the first tracks in the same request.
    pub async fn create_playlist(
        &self,
        title: &str,
        description: &str,
        privacy: Privacy,
        video_ids: &[String],
    ) -> Result<String> {
        self.require_session()?;
        let mut body = json!({
            "title": title,
            "description": description,
            "privacyStatus": privacy.as_str(),
        });
        if !video_ids.is_empty() {
            body["videoIds"] = json!(video_ids);
        }
        let json = self.client.post("playlist/create", body, "").await?;
        parse_created_playlist(&json)
            .ok_or_else(|| Error::Config("playlist/create answered without an id".into()))
    }

    /// Adds tracks at the end of one of the user's playlists (duplicates are
    /// skipped by YouTube Music). Callers batch and pace the requests.
    pub async fn add_playlist_items(&self, playlist_id: &str, video_ids: &[String]) -> Result<()> {
        self.require_session()?;
        if video_ids.is_empty() {
            return Ok(());
        }
        let id = playlist_id.strip_prefix("VL").unwrap_or(playlist_id);
        let actions: Vec<_> = video_ids
            .iter()
            .map(|v| {
                json!({
                    "action": "ACTION_ADD_VIDEO",
                    "addedVideoId": v,
                    "dedupeOption": "DEDUPE_OPTION_SKIP",
                })
            })
            .collect();
        let json = self
            .client
            .post(
                "browse/edit_playlist",
                json!({ "playlistId": id, "actions": actions }),
                "",
            )
            .await?;
        if edit_succeeded(&json) {
            Ok(())
        } else {
            Err(Error::Config("edit_playlist did not succeed".into()))
        }
    }

    /// Every track of a playlist, following continuations (at most `max` tracks).
    pub async fn get_playlist_all(&self, id: &str, max: usize) -> Result<Playlist> {
        let mut playlist = if id == "LM" || id == "VLLM" {
            self.get_liked_songs().await?
        } else {
            self.get_playlist(id).await?
        };
        let mut token = playlist.continuation.take();
        while let Some(t) = token {
            if playlist.tracks.len() >= max {
                break;
            }
            let page = self.get_playlist_continuation(&t).await?;
            if page.tracks.is_empty() {
                break;
            }
            playlist.tracks.extend(page.tracks);
            token = page.continuation;
        }
        playlist.tracks.truncate(max);
        Ok(playlist)
    }

    /// Home shelves (first page plus a couple of continuations, repeated
    /// titles dropped). Cached one hour, revalidated in the background.
    pub async fn get_home(&self) -> Result<browse::HomePage> {
        let key = self.locale_key("home", "");
        self.cached(key, ttl::HOME, move |client| async move {
            let json = Self::browse(&client, json!({ "browseId": "FEmusic_home" })).await?;
            let mut page = browse::parse_home(&json);
            for _ in 0..2 {
                if page.shelves.len() >= HOME_SHELVES {
                    break;
                }
                let Some(token) = page.continuation.take() else {
                    break;
                };
                let q = format!("&ctoken={token}&continuation={token}&type=next");
                let more = match client.post("browse", json!({}), &q).await {
                    Ok(json) => browse::parse_home_continuation(&json),
                    Err(e) => {
                        tracing::debug!("home continuation failed: {e}");
                        break;
                    }
                };
                for shelf in more.shelves {
                    if !page.shelves.iter().any(|s| s.title == shelf.title) {
                        page.shelves.push(shelf);
                    }
                }
                page.continuation = more.continuation;
            }
            Ok(page)
        })
        .await
    }

    /// Charts for the configured country (`gl`): top videos, artists…
    pub async fn get_charts(&self) -> Result<browse::HomePage> {
        let key = self.locale_key("charts", "");
        let country = self.client.locale().gl;
        self.cached(key, ttl::CHARTS, move |client| {
            let country = country.clone();
            async move {
                let body = json!({
                    "browseId": "FEmusic_charts",
                    "formData": { "selectedValues": [country] },
                });
                Ok(browse::parse_home(&Self::browse(&client, body).await?))
            }
        })
        .await
    }

    /// New albums, singles and music videos.
    pub async fn get_new_releases(&self) -> Result<browse::HomePage> {
        let key = self.locale_key("new_releases", "");
        self.cached(key, ttl::NEW_RELEASES, move |client| async move {
            let json = Self::browse(&client, json!({ "browseId": "FEmusic_new_releases" })).await?;
            Ok(browse::parse_home(&json))
        })
        .await
    }

    /// Mood and genre buttons.
    pub async fn get_mood_categories(&self) -> Result<Vec<browse::MoodSection>> {
        let key = self.locale_key("moods", "");
        self.cached(key, ttl::MOODS, move |client| async move {
            let body = json!({ "browseId": "FEmusic_moods_and_genres" });
            Ok(browse::parse_mood_categories(
                &Self::browse(&client, body).await?,
            ))
        })
        .await
    }

    /// Playlists of one mood or genre (`params` from [`browse::MoodCategory`]).
    pub async fn get_mood_playlists(&self, params: &str) -> Result<browse::HomePage> {
        let params = params.to_owned();
        let key = self.locale_key("mood", &params);
        self.cached(key, ttl::MOODS, move |client| {
            let params = params.clone();
            async move {
                let body = json!({
                    "browseId": "FEmusic_moods_and_genres_category",
                    "params": params,
                });
                Ok(browse::parse_home(&Self::browse(&client, body).await?))
            }
        })
        .await
    }

    /// Lyrics behind a watch playlist's `lyrics_id` (not cached here: the
    /// app keeps lyrics in its own table).
    pub async fn get_lyrics(&self, browse_id: &str) -> Result<Option<watch::YtLyrics>> {
        let json = Self::browse(&self.client, json!({ "browseId": browse_id })).await?;
        Ok(watch::parse_lyrics(&json))
    }
}

/// Home shelves worth fetching up front.
const HOME_SHELVES: usize = 8;

fn store<T: Serialize>(cache: &dyn KvCache, key: &str, value: &T, ttl_s: i64) {
    match serde_json::to_vec(value) {
        Ok(bytes) => cache.put(key, bytes, ttl_s),
        Err(e) => tracing::warn!(key, "cannot serialize cache value: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use sonora_common::cache::{CacheEntry, MemoryCache};

    use super::*;

    fn offline_ytm(cache: Arc<MemoryCache>) -> Ytm {
        let mut cfg = config::ClientsFile::bundled().unwrap().music;
        cfg.api_base = "http://127.0.0.1:9/".into(); // discard port: any request fails fast
        Ytm::new(
            InnertubeClient::new(reqwest::Client::new(), cfg, Locale::default()),
            Some(cache),
        )
    }

    #[tokio::test]
    async fn fresh_cache_hit_skips_network() {
        let cache = Arc::new(MemoryCache::default());
        let page = SearchPage {
            continuation: Some("tok".into()),
            ..Default::default()
        };
        let key = search::cache_key("abba", None, "es", "ES");
        cache.put(&key, serde_json::to_vec(&page).unwrap(), 600);
        let got = offline_ytm(cache).search("abba", None, None).await.unwrap();
        assert_eq!(got, page);
    }

    #[tokio::test]
    async fn stale_hit_is_returned_while_refreshing() {
        let cache = Arc::new(MemoryCache::default());
        let page = SearchPage {
            continuation: Some("old".into()),
            ..Default::default()
        };
        let key = search::cache_key("abba", None, "es", "ES");
        cache.insert(
            &key,
            CacheEntry {
                value: serde_json::to_vec(&page).unwrap(),
                fetched_at: 0,
                ttl_s: 1,
            },
        );
        let got = offline_ytm(cache).search("abba", None, None).await.unwrap();
        assert_eq!(got.continuation.as_deref(), Some("old"));
    }
}

#[cfg(test)]
mod write_tests {
    use super::*;

    #[test]
    fn write_answers_are_read() {
        let created = json!({ "status": "STATUS_SUCCEEDED", "playlistId": "PLabc" });
        assert_eq!(parse_created_playlist(&created).as_deref(), Some("PLabc"));
        assert_eq!(parse_created_playlist(&json!({})), None);
        assert!(edit_succeeded(&json!({ "status": "STATUS_SUCCEEDED" })));
        assert!(!edit_succeeded(&json!({ "status": "STATUS_FAILED" })));
        assert_eq!(Privacy::Private.as_str(), "PRIVATE");
    }
}
