//! Spotify as a sync provider (docs/specs/sync.md, "Spotify"), with the Web
//! API as changed in February 2026: playlist contents under `/items` (the
//! track in `item`, `track` kept as a deprecated alias), playlists created
//! with `POST /me/playlists`, search limited to 10 results, no ISRC in track
//! objects, and only playlists the user owns or collaborates on are readable.
//! Development-mode apps need the app owner to have Spotify Premium.
//!
//! Tokens come from a [`TokenSource`]: the OAuth flow of the user's own app,
//! or the session of the Spotify web player (`src-tauri/src/spotify_web.rs`),
//! which needs neither a developer app nor Premium. The Web API refuses
//! web-player tokens, so with those every call goes to the web player's own
//! API instead ([`crate::pathfinder`]).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use crate::oauth::{self, Pkce, Tokens};
use crate::pathfinder::{self as pf, PATHFINDER, SPCLIENT};
use crate::provider::{
    BoxFuture, MusicProvider, ProviderError, ProviderId, ProviderResult, RemoteKind,
    RemotePlaylist, RemoteTrack, TrackQuery,
};

pub const API: &str = "https://api.spotify.com/v1";
pub const AUTHORIZE_URL: &str = "https://accounts.spotify.com/authorize";
pub const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
/// Spotify accepts the loopback IP, not `localhost`.
pub const REDIRECT_PORT: u16 = 43210;
pub const REDIRECT_PATH: &str = "/callback";
pub const SCOPES: &str = "playlist-read-private playlist-read-collaborative \
playlist-modify-private playlist-modify-public user-library-read";

/// Search results per request (the API maximum since February 2026).
const SEARCH_LIMIT: usize = 10;
/// Tracks per `POST /playlists/{id}/items`.
pub const ADD_BATCH: usize = 100;
/// Tracks per page when reading a playlist.
const PAGE: usize = 50;
/// Most tracks read from one playlist.
const MAX_PLAYLIST_TRACKS: usize = 10_000;
/// URIs per `PUT/DELETE /me/library`.
const LIBRARY_BATCH: usize = 40;
/// Largest playlist cover the API accepts.
const MAX_COVER_BYTES: usize = 256 * 1024;

pub fn redirect_uri() -> String {
    format!("http://127.0.0.1:{REDIRECT_PORT}{REDIRECT_PATH}")
}

/// The URL the user opens to allow Sonora.
pub fn authorize_url(client_id: &str, pkce: &Pkce, state: &str) -> String {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", &redirect_uri())
        .append_pair("code_challenge_method", "S256")
        .append_pair("code_challenge", &pkce.challenge)
        .append_pair("scope", SCOPES)
        .append_pair("state", state)
        .finish();
    format!("{AUTHORIZE_URL}?{query}")
}

// ------------------------------------------------------------------ parsing

#[derive(Debug, Deserialize)]
struct SpArtist {
    name: String,
}

#[derive(Debug, Deserialize)]
struct SpImage {
    url: String,
}

#[derive(Debug, Deserialize)]
struct SpAlbum {
    name: String,
    #[serde(default)]
    images: Vec<SpImage>,
}

#[derive(Debug, Deserialize)]
struct SpExternalIds {
    isrc: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SpTrack {
    id: Option<String>,
    name: String,
    #[serde(default)]
    artists: Vec<SpArtist>,
    album: Option<SpAlbum>,
    duration_ms: Option<u64>,
    external_ids: Option<SpExternalIds>,
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SpItem {
    item: Option<SpTrack>,
    /// Deprecated alias of `item`.
    track: Option<SpTrack>,
    #[serde(default)]
    is_local: bool,
}

#[derive(Debug, Deserialize)]
struct Paging<T> {
    items: Vec<T>,
    next: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SpCount {
    total: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct SpOwner {
    display_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SpPlaylist {
    id: String,
    name: String,
    description: Option<String>,
    #[serde(default)]
    images: Option<Vec<SpImage>>,
    owner: Option<SpOwner>,
    /// `items` since February 2026, `tracks` before.
    items: Option<SpCount>,
    tracks: Option<SpCount>,
}

#[derive(Debug, Deserialize)]
struct SearchAnswer {
    tracks: Option<Paging<Option<SpTrack>>>,
}

#[derive(Debug, Deserialize)]
struct Created {
    id: String,
}

fn to_remote(t: SpTrack) -> Option<RemoteTrack> {
    // Episodes and local files have no track id we could add elsewhere.
    if t.kind.as_deref().is_some_and(|k| k != "track") {
        return None;
    }
    let id = t.id?;
    let thumbnail = t
        .album
        .as_ref()
        .and_then(|a| a.images.first())
        .map(|i| i.url.clone());
    Some(RemoteTrack {
        id,
        title: t.name,
        artists: t.artists.into_iter().map(|a| a.name).collect(),
        album: t.album.map(|a| a.name),
        duration_ms: t.duration_ms,
        isrc: t.external_ids.and_then(|e| e.isrc),
        kind: RemoteKind::Song,
        thumbnail,
    })
}

fn parse_err(e: serde_json::Error) -> ProviderError {
    ProviderError::Other(format!("unexpected Spotify answer: {e}"))
}

/// A page of playlist items: tracks and the next page URL.
fn parse_items_page(body: &str) -> ProviderResult<(Vec<RemoteTrack>, Option<String>)> {
    let page: Paging<SpItem> = serde_json::from_str(body).map_err(parse_err)?;
    let tracks = page
        .items
        .into_iter()
        .filter(|i| !i.is_local)
        .filter_map(|i| i.item.or(i.track))
        .filter_map(to_remote)
        .collect();
    Ok((tracks, page.next))
}

#[derive(Debug, Deserialize)]
struct SpSaved<T> {
    #[serde(alias = "album")]
    track: Option<T>,
}

#[derive(Debug, Deserialize)]
struct SpFullAlbum {
    id: String,
    name: String,
    #[serde(default)]
    artists: Vec<SpArtist>,
    #[serde(default)]
    images: Vec<SpImage>,
}

#[derive(Debug, Deserialize)]
struct SpFullArtist {
    id: String,
    name: String,
    #[serde(default)]
    images: Vec<SpImage>,
}

#[derive(Debug, Deserialize)]
struct SpArtistsCursor {
    artists: Paging<SpFullArtist>,
}

/// A page of "Liked Songs".
fn parse_saved_tracks_page(body: &str) -> ProviderResult<(Vec<RemoteTrack>, Option<String>)> {
    let page: Paging<SpSaved<SpTrack>> = serde_json::from_str(body).map_err(parse_err)?;
    let tracks = page
        .items
        .into_iter()
        .filter_map(|s| s.track)
        .filter_map(to_remote)
        .collect();
    Ok((tracks, page.next))
}

fn parse_saved_albums_page(body: &str) -> ProviderResult<(Vec<RemoteItem>, Option<String>)> {
    let page: Paging<SpSaved<SpFullAlbum>> = serde_json::from_str(body).map_err(parse_err)?;
    let items = page
        .items
        .into_iter()
        .filter_map(|s| s.track)
        .map(|a| RemoteItem {
            id: a.id,
            name: a.name,
            artists: a.artists.into_iter().map(|x| x.name).collect(),
            thumbnail: a.images.into_iter().next().map(|i| i.url),
        })
        .collect();
    Ok((items, page.next))
}

fn parse_followed_artists_page(body: &str) -> ProviderResult<(Vec<RemoteItem>, Option<String>)> {
    let page: SpArtistsCursor = serde_json::from_str(body).map_err(parse_err)?;
    let items = page
        .artists
        .items
        .into_iter()
        .map(|a| RemoteItem {
            id: a.id,
            name: a.name,
            artists: Vec::new(),
            thumbnail: a.images.into_iter().next().map(|i| i.url),
        })
        .collect();
    Ok((items, page.artists.next))
}

fn parse_search_items(body: &str, kind: &str) -> ProviderResult<Vec<RemoteItem>> {
    #[derive(Deserialize)]
    struct Answer {
        albums: Option<Paging<Option<SpFullAlbum>>>,
        artists: Option<Paging<Option<SpFullArtist>>>,
    }
    let a: Answer = serde_json::from_str(body).map_err(parse_err)?;
    Ok(if kind == "album" {
        a.albums
            .map(|p| p.items)
            .unwrap_or_default()
            .into_iter()
            .flatten()
            .map(|x| RemoteItem {
                id: x.id,
                name: x.name,
                artists: x.artists.into_iter().map(|a| a.name).collect(),
                thumbnail: x.images.into_iter().next().map(|i| i.url),
            })
            .collect()
    } else {
        a.artists
            .map(|p| p.items)
            .unwrap_or_default()
            .into_iter()
            .flatten()
            .map(|x| RemoteItem {
                id: x.id,
                name: x.name,
                artists: Vec::new(),
                thumbnail: x.images.into_iter().next().map(|i| i.url),
            })
            .collect()
    })
}

fn parse_playlists_page(body: &str) -> ProviderResult<(Vec<RemotePlaylist>, Option<String>)> {
    let page: Paging<Option<SpPlaylist>> = serde_json::from_str(body).map_err(parse_err)?;
    let lists = page
        .items
        .into_iter()
        .flatten()
        .map(|p| RemotePlaylist {
            id: p.id,
            title: p.name,
            description: p.description.filter(|d| !d.is_empty()),
            track_count: p.items.or(p.tracks).and_then(|c| c.total),
            thumbnail: p
                .images
                .and_then(|imgs| imgs.into_iter().next())
                .map(|i| i.url),
            owner: p.owner.and_then(|o| o.display_name),
        })
        .collect();
    Ok((lists, page.next))
}

fn parse_search(body: &str) -> ProviderResult<Vec<RemoteTrack>> {
    let a: SearchAnswer = serde_json::from_str(body).map_err(parse_err)?;
    Ok(a.tracks
        .map(|p| {
            p.items
                .into_iter()
                .flatten()
                .filter_map(to_remote)
                .collect()
        })
        .unwrap_or_default())
}

/// Spotify search with field filters: `track:"…" artist:"…"`.
pub fn filtered_query(query: &TrackQuery) -> String {
    let norm = crate::matcher::normalize_title(&query.title);
    let mut q = format!("track:\"{}\"", norm.title);
    if let Some(a) = query.artists.first() {
        q.push_str(&format!(" artist:\"{}\"", crate::matcher::fold(a)));
    }
    q
}

// ------------------------------------------------------------------- client

/// Called with new tokens so the app can store them (keychain).
pub type TokenSink = Arc<dyn Fn(&Tokens) + Send + Sync>;

/// Where access tokens come from.
pub trait TokenSource: Send + Sync {
    /// A valid access token; `refresh` asks for a new one (after a 401).
    fn token(&self, refresh: bool) -> BoxFuture<'_, ProviderResult<String>>;

    /// Extra headers sent with every request (the web player's client token).
    fn headers(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Whether the tokens belong to the web player, which the Web API
    /// refuses: calls then go to the web player's own API.
    fn web_player(&self) -> bool {
        false
    }
}

/// OAuth tokens of the user's own Spotify app, refreshed when stale.
struct OAuthSource {
    http: reqwest::Client,
    client_id: String,
    tokens: Mutex<Tokens>,
    on_tokens: TokenSink,
}

impl OAuthSource {
    fn current(&self) -> Tokens {
        self.tokens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    async fn refresh_tokens(&self) -> ProviderResult<String> {
        let old = self.current();
        let refresh_token = old
            .refresh_token
            .clone()
            .ok_or(ProviderError::NotSignedIn)?;
        let client = oauth::Client {
            token_url: TOKEN_URL,
            id: &self.client_id,
            secret: None,
        };
        let fresh = oauth::refresh(&self.http, client, &refresh_token).await?;
        (self.on_tokens)(&fresh);
        let access = fresh.access_token.clone();
        *self
            .tokens
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = fresh;
        Ok(access)
    }
}

impl TokenSource for OAuthSource {
    fn token(&self, refresh: bool) -> BoxFuture<'_, ProviderResult<String>> {
        Box::pin(async move {
            let t = self.current();
            if refresh || t.stale(sonora_common::cache::unix_now()) {
                self.refresh_tokens().await
            } else {
                Ok(t.access_token)
            }
        })
    }
}

pub struct SpotifyProvider {
    http: reqwest::Client,
    source: Arc<dyn TokenSource>,
    /// The account's username, needed by some web player calls.
    username: Mutex<Option<String>>,
}

/// A saved album or followed artist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteItem {
    pub id: String,
    pub name: String,
    pub artists: Vec<String>,
    pub thumbnail: Option<String>,
}

enum Body {
    None,
    Json(serde_json::Value),
    /// Base64 of a JPEG (playlist covers).
    Jpeg(String),
    /// Raw JPEG bytes (web player cover uploads).
    JpegBytes(Vec<u8>),
}

/// Items per web player page.
const WEB_PAGE: usize = 100;
/// Per call: big library pages can take long on slow links.
const CALL_TIMEOUT: Duration = Duration::from_secs(45);
/// Retries of dropped connections, cut bodies and 5xx.
const CALL_RETRIES: u32 = 3;

impl SpotifyProvider {
    /// With the OAuth tokens of the user's own Spotify app.
    pub fn new(
        http: reqwest::Client,
        client_id: String,
        tokens: Tokens,
        on_tokens: TokenSink,
    ) -> Self {
        let source = OAuthSource {
            http: http.clone(),
            client_id,
            tokens: Mutex::new(tokens),
            on_tokens,
        };
        Self::with_source(http, Arc::new(source))
    }

    /// With any token source (the web player session).
    pub fn with_source(http: reqwest::Client, source: Arc<dyn TokenSource>) -> Self {
        Self {
            http,
            source,
            username: Mutex::new(None),
        }
    }

    fn web(&self) -> bool {
        self.source.web_player()
    }

    /// One API call: refreshes the token once on 401, reports 429 and 403,
    /// and retries dropped connections, cut bodies and 5xx a few times
    /// (big library pages are slow: they get a long timeout of their own).
    async fn call(&self, method: reqwest::Method, url: &str, body: Body) -> ProviderResult<String> {
        let mut token = self.source.token(false).await?;
        let mut refreshed = false;
        let mut transient = 0u32;
        loop {
            let retry = |transient: &mut u32, why: String| -> ProviderResult<Duration> {
                *transient += 1;
                if *transient > CALL_RETRIES {
                    return Err(ProviderError::Other(why));
                }
                Ok(Duration::from_millis(800 * 3u64.pow(*transient - 1)))
            };
            let mut req = self
                .http
                .request(method.clone(), url)
                .bearer_auth(&token)
                .timeout(CALL_TIMEOUT);
            for (name, value) in self.source.headers() {
                req = req.header(name, value);
            }
            match &body {
                Body::None => {}
                Body::Json(v) => req = req.json(v),
                Body::Jpeg(b64) => {
                    req = req
                        .header(reqwest::header::CONTENT_TYPE, "image/jpeg")
                        .body(b64.clone());
                }
                Body::JpegBytes(bytes) => {
                    req = req
                        .header(reqwest::header::CONTENT_TYPE, "image/jpeg")
                        .body(bytes.clone());
                }
            }
            let res = match req.send().await {
                Ok(res) => res,
                Err(e) => {
                    let wait = retry(&mut transient, e.to_string())?;
                    tokio::time::sleep(wait).await;
                    continue;
                }
            };
            let status = res.status().as_u16();
            match status {
                401 if !refreshed => {
                    refreshed = true;
                    token = self.source.token(true).await?;
                    continue;
                }
                401 => return Err(ProviderError::NotSignedIn),
                429 => {
                    let secs = res
                        .headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(30);
                    return Err(ProviderError::RateLimited(secs));
                }
                403 => {
                    let text = res.text().await.unwrap_or_default();
                    return Err(ProviderError::Forbidden(text));
                }
                500 | 502 | 503 | 504 => {
                    let wait = retry(&mut transient, format!("Spotify HTTP {status}"))?;
                    tokio::time::sleep(wait).await;
                }
                s if !(200..300).contains(&s) => {
                    return Err(ProviderError::Other(format!("Spotify HTTP {s}")));
                }
                _ => match res.text().await {
                    Ok(text) => return Ok(text),
                    // The body was cut (slow link or a reset): ask again.
                    Err(e) => {
                        let wait = retry(&mut transient, e.to_string())?;
                        tokio::time::sleep(wait).await;
                    }
                },
            }
        }
    }

    async fn get(&self, url: &str) -> ProviderResult<String> {
        self.call(reqwest::Method::GET, url, Body::None).await
    }

    // ------------------------------------------------ web player API

    /// One pathfinder query; returns its `data`.
    async fn gql(
        &self,
        op: pf::Op,
        variables: serde_json::Value,
    ) -> ProviderResult<serde_json::Value> {
        let body = self
            .call(
                reqwest::Method::POST,
                PATHFINDER,
                Body::Json(pf::request(op, variables)),
            )
            .await?;
        pf::data(&body)
    }

    /// (username, display name), cached.
    async fn web_profile(&self) -> ProviderResult<(String, String)> {
        let (username, name) = pf::profile(&self.gql(pf::PROFILE, json!({})).await?)?;
        *self
            .username
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(username.clone());
        Ok((username, name))
    }

    async fn web_username(&self) -> ProviderResult<String> {
        let cached = self
            .username
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        match cached {
            Some(u) => Ok(u),
            None => Ok(self.web_profile().await?.0),
        }
    }

    async fn web_saved_tracks(&self, max: usize) -> ProviderResult<Vec<RemoteTrack>> {
        let mut out = Vec::new();
        let mut offset = 0;
        loop {
            let data = self
                .gql(
                    pf::LIBRARY_TRACKS,
                    json!({ "offset": offset, "limit": WEB_PAGE }),
                )
                .await?;
            let page = pf::library_tracks(&data);
            out.extend(page.items);
            offset += WEB_PAGE;
            // Unavailable tracks are skipped, so pages may be short: page
            // by offset, not by what came back.
            if offset >= page.total || out.len() >= max {
                break;
            }
        }
        out.truncate(max);
        Ok(out)
    }

    /// Every library item behind `filter`, parsed with `parse`.
    async fn web_library<T>(
        &self,
        filter: &str,
        parse: impl Fn(&serde_json::Value) -> pf::Page<T>,
    ) -> ProviderResult<Vec<T>> {
        let mut out = Vec::new();
        let mut offset = 0;
        loop {
            let data = self
                .gql(pf::LIBRARY, pf::library_vars(filter, offset, WEB_PAGE))
                .await?;
            let page = parse(&data);
            out.extend(page.items);
            offset += WEB_PAGE;
            if offset >= page.total {
                break;
            }
        }
        Ok(out)
    }

    async fn web_playlists(&self) -> ProviderResult<Vec<RemotePlaylist>> {
        self.web_library("Playlists", pf::library_playlists).await
    }

    async fn web_library_entities(
        &self,
        filter: &str,
        kind: &str,
    ) -> ProviderResult<Vec<RemoteItem>> {
        self.web_library(filter, |d| pf::library_entities(d, kind))
            .await
    }

    /// Every item of a playlist, with the uids edits need.
    async fn web_entries(&self, playlist_id: &str) -> ProviderResult<Vec<pf::Entry>> {
        let uri = format!("spotify:playlist:{playlist_id}");
        let mut out = Vec::new();
        let mut offset = 0;
        loop {
            let data = self
                .gql(
                    pf::PLAYLIST_CONTENTS,
                    json!({ "uri": uri, "offset": offset, "limit": WEB_PAGE }),
                )
                .await?;
            let page = pf::playlist_entries(&data)?;
            out.extend(page.items);
            offset += WEB_PAGE;
            if offset >= page.total || out.len() >= MAX_PLAYLIST_TRACKS {
                break;
            }
        }
        Ok(out)
    }

    async fn web_add(&self, playlist_id: &str, ids: &[String]) -> ProviderResult<()> {
        for batch in ids.chunks(ADD_BATCH) {
            let uris: Vec<String> = batch
                .iter()
                .map(|id| format!("spotify:track:{id}"))
                .collect();
            self.gql(
                pf::ADD_TO_PLAYLIST,
                json!({
                    "playlistUri": format!("spotify:playlist:{playlist_id}"),
                    "playlistItemUris": uris,
                    "newPosition": pf::position_bottom(),
                }),
            )
            .await?;
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        Ok(())
    }

    async fn web_remove_uids(&self, playlist_id: &str, uids: &[String]) -> ProviderResult<()> {
        for batch in uids.chunks(ADD_BATCH) {
            self.gql(
                pf::REMOVE_FROM_PLAYLIST,
                json!({
                    "playlistUri": format!("spotify:playlist:{playlist_id}"),
                    "uids": batch,
                }),
            )
            .await?;
        }
        Ok(())
    }

    /// Applies a change (attributes) to a playlist through spclient.
    async fn playlist_change(&self, id: &str, change: serde_json::Value) -> ProviderResult<()> {
        self.call(
            reqwest::Method::POST,
            &format!("{SPCLIENT}/playlist/v2/playlist/{id}/changes"),
            Body::Json(change),
        )
        .await?;
        Ok(())
    }

    /// Creates a playlist and adds it to the user's list; returns its id.
    async fn web_create(&self, name: &str, description: &str) -> ProviderResult<String> {
        let answer = self
            .call(
                reqwest::Method::POST,
                &format!("{SPCLIENT}/playlist/v2/playlist"),
                Body::Json(pf::create_body(name, description)),
            )
            .await?;
        let uri = pf::created_uri(&answer)?;
        let username = self.web_username().await?;
        let now_ms = sonora_common::cache::unix_now().max(0) as u64 * 1000;
        self.call(
            reqwest::Method::POST,
            &format!(
                "{SPCLIENT}/playlist/v2/user/{}/rootlist/changes",
                url::form_urlencoded::byte_serialize(username.as_bytes()).collect::<String>()
            ),
            Body::Json(pf::rootlist_add(&uri, now_ms)),
        )
        .await?;
        Ok(pf::id_of(&uri).to_owned())
    }

    /// Uploads a cover, registers it and sets it on the playlist.
    async fn web_set_cover(&self, id: &str, jpeg: &[u8]) -> ProviderResult<()> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Upload {
            upload_token: String,
        }
        #[derive(Deserialize)]
        struct Registered {
            picture: String,
        }
        let upload: Upload = serde_json::from_str(
            &self
                .call(
                    reqwest::Method::POST,
                    pf::IMAGE_UPLOAD,
                    Body::JpegBytes(jpeg.to_vec()),
                )
                .await?,
        )
        .map_err(parse_err)?;
        let registered: Registered = serde_json::from_str(
            &self
                .call(
                    reqwest::Method::POST,
                    &format!("{SPCLIENT}/playlist/v2/playlist/{id}/register-image"),
                    Body::Json(json!({ "uploadToken": upload.upload_token })),
                )
                .await?,
        )
        .map_err(parse_err)?;
        self.playlist_change(
            id,
            pf::attributes_change(json!({ "picture": registered.picture })),
        )
        .await
    }

    /// Display name of the signed-in user (checks the connection).
    pub async fn account_name(&self) -> ProviderResult<String> {
        if self.web() {
            return Ok(self.web_profile().await?.1);
        }
        #[derive(Deserialize)]
        struct Me {
            display_name: Option<String>,
            id: String,
        }
        let me: Me =
            serde_json::from_str(&self.get(&format!("{API}/me")).await?).map_err(parse_err)?;
        Ok(me.display_name.unwrap_or(me.id))
    }

    /// Every liked song ("Liked Songs"), newest first.
    pub async fn saved_tracks(&self, max: usize) -> ProviderResult<Vec<RemoteTrack>> {
        if self.web() {
            return self.web_saved_tracks(max).await;
        }
        let mut out = Vec::new();
        let mut next = Some(format!("{API}/me/tracks?limit=50"));
        while let Some(url) = next {
            let (tracks, more) = parse_saved_tracks_page(&self.get(&url).await?)?;
            out.extend(tracks);
            next = more.filter(|_| out.len() < max);
        }
        Ok(out)
    }

    /// Saved albums.
    pub async fn saved_albums(&self) -> ProviderResult<Vec<RemoteItem>> {
        if self.web() {
            return self.web_library_entities("Albums", "Album").await;
        }
        let mut out = Vec::new();
        let mut next = Some(format!("{API}/me/albums?limit=50"));
        while let Some(url) = next {
            let (items, more) = parse_saved_albums_page(&self.get(&url).await?)?;
            out.extend(items);
            next = more;
        }
        Ok(out)
    }

    /// Followed artists (cursor paging).
    pub async fn followed_artists(&self) -> ProviderResult<Vec<RemoteItem>> {
        if self.web() {
            return self.web_library_entities("Artists", "Artist").await;
        }
        let mut out = Vec::new();
        let mut next = Some(format!("{API}/me/following?type=artist&limit=50"));
        while let Some(url) = next {
            let (items, more) = parse_followed_artists_page(&self.get(&url).await?)?;
            out.extend(items);
            next = more;
        }
        Ok(out)
    }

    /// Saves (`true`) or removes items from the library: tracks, albums,
    /// artists or playlists, as `spotify:<kind>:<id>` URIs.
    pub async fn set_saved(&self, uris: &[String], saved: bool) -> ProviderResult<()> {
        if self.web() {
            let op = if saved {
                pf::ADD_TO_LIBRARY
            } else {
                pf::REMOVE_FROM_LIBRARY
            };
            for batch in uris.chunks(LIBRARY_BATCH) {
                self.gql(op, json!({ "libraryItemUris": batch })).await?;
            }
            return Ok(());
        }
        let method = if saved {
            reqwest::Method::PUT
        } else {
            reqwest::Method::DELETE
        };
        for batch in uris.chunks(LIBRARY_BATCH) {
            let query = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("uris", &batch.join(","))
                .finish();
            self.call(
                method.clone(),
                &format!("{API}/me/library?{query}"),
                Body::None,
            )
            .await?;
        }
        Ok(())
    }

    /// Renames a playlist and changes its description.
    pub async fn update_playlist(
        &self,
        id: &str,
        name: &str,
        description: &str,
    ) -> ProviderResult<()> {
        if self.web() {
            let change = pf::attributes_change(json!({ "name": name, "description": description }));
            return self.playlist_change(id, change).await;
        }
        self.call(
            reqwest::Method::PUT,
            &format!("{API}/playlists/{id}"),
            Body::Json(json!({ "name": name, "description": description })),
        )
        .await?;
        Ok(())
    }

    /// Replaces a playlist's cover with a JPEG (at most 256 KB).
    pub async fn set_playlist_cover(&self, id: &str, jpeg: &[u8]) -> ProviderResult<()> {
        use base64::Engine;
        if jpeg.len() > MAX_COVER_BYTES {
            return Err(ProviderError::Other("cover larger than 256 KB".into()));
        }
        if self.web() {
            return self.web_set_cover(id, jpeg).await;
        }
        let b64 = base64::engine::general_purpose::STANDARD.encode(jpeg);
        self.call(
            reqwest::Method::PUT,
            &format!("{API}/playlists/{id}/images"),
            Body::Jpeg(b64),
        )
        .await?;
        Ok(())
    }

    /// Removes every occurrence of the tracks from a playlist.
    pub async fn remove_tracks(&self, playlist_id: &str, ids: &[String]) -> ProviderResult<()> {
        if self.web() {
            let wanted: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
            let uids: Vec<String> = self
                .web_entries(playlist_id)
                .await?
                .into_iter()
                .filter(|e| {
                    e.track
                        .as_ref()
                        .is_some_and(|t| wanted.contains(t.id.as_str()))
                })
                .map(|e| e.uid)
                .collect();
            return self.web_remove_uids(playlist_id, &uids).await;
        }
        for batch in ids.chunks(ADD_BATCH) {
            let items: Vec<_> = batch
                .iter()
                .map(|id| json!({ "uri": format!("spotify:track:{id}") }))
                .collect();
            self.call(
                reqwest::Method::DELETE,
                &format!("{API}/playlists/{playlist_id}/items"),
                Body::Json(json!({ "items": items })),
            )
            .await?;
        }
        Ok(())
    }

    /// Moves `length` items starting at `from` to before position `to`.
    pub async fn move_tracks(
        &self,
        playlist_id: &str,
        from: usize,
        length: usize,
        to: usize,
    ) -> ProviderResult<()> {
        if self.web() {
            let entries = self.web_entries(playlist_id).await?;
            let uids: Vec<&str> = entries
                .iter()
                .skip(from)
                .take(length)
                .map(|e| e.uid.as_str())
                .collect();
            let before = entries.get(to).map(|e| e.uid.as_str());
            self.gql(
                pf::MOVE_IN_PLAYLIST,
                json!({
                    "playlistUri": format!("spotify:playlist:{playlist_id}"),
                    "uids": uids,
                    "newPosition": pf::position_before(before),
                }),
            )
            .await?;
            return Ok(());
        }
        self.call(
            reqwest::Method::PUT,
            &format!("{API}/playlists/{playlist_id}/items"),
            Body::Json(json!({ "range_start": from, "range_length": length, "insert_before": to })),
        )
        .await?;
        Ok(())
    }

    /// Replaces the whole contents of a playlist, in this order.
    pub async fn replace_tracks(&self, playlist_id: &str, ids: &[String]) -> ProviderResult<()> {
        if self.web() {
            let uids: Vec<String> = self
                .web_entries(playlist_id)
                .await?
                .into_iter()
                .map(|e| e.uid)
                .collect();
            self.web_remove_uids(playlist_id, &uids).await?;
            return self.web_add(playlist_id, ids).await;
        }
        let uris: Vec<String> = ids.iter().map(|id| format!("spotify:track:{id}")).collect();
        let (first, rest) = uris.split_at(uris.len().min(ADD_BATCH));
        self.call(
            reqwest::Method::PUT,
            &format!("{API}/playlists/{playlist_id}/items"),
            Body::Json(json!({ "uris": first })),
        )
        .await?;
        for batch in rest.chunks(ADD_BATCH) {
            self.call(
                reqwest::Method::POST,
                &format!("{API}/playlists/{playlist_id}/items"),
                Body::Json(json!({ "uris": batch })),
            )
            .await?;
        }
        Ok(())
    }

    /// Albums (`kind = "album"`) or artists (`"artist"`) matching `q`.
    pub async fn search_items(&self, kind: &str, q: &str) -> ProviderResult<Vec<RemoteItem>> {
        if self.web() {
            let vars = pf::search_vars(q, SEARCH_LIMIT);
            return Ok(if kind == "album" {
                pf::search_albums(&self.gql(pf::SEARCH_ALBUMS, vars).await?)
            } else {
                pf::search_artists(&self.gql(pf::SEARCH_ARTISTS, vars).await?)
            });
        }
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("q", q)
            .append_pair("type", kind)
            .append_pair("limit", &SEARCH_LIMIT.to_string())
            .finish();
        parse_search_items(&self.get(&format!("{API}/search?{query}")).await?, kind)
    }

    /// Unfollows (deletes, for its owner) a playlist.
    pub async fn delete_playlist(&self, id: &str) -> ProviderResult<()> {
        self.set_saved(&[format!("spotify:playlist:{id}")], false)
            .await
    }

    /// The playlist's `snapshot_id`: it changes with every edit.
    pub async fn playlist_snapshot(&self, id: &str) -> ProviderResult<String> {
        if self.web() {
            // Item uids change with every edit.
            let uids: Vec<String> = self
                .web_entries(id)
                .await?
                .into_iter()
                .map(|e| e.uid)
                .collect();
            return Ok(uids.join(","));
        }
        #[derive(Deserialize)]
        struct Snap {
            snapshot_id: String,
        }
        let s: Snap = serde_json::from_str(
            &self
                .get(&format!("{API}/playlists/{id}?fields=snapshot_id"))
                .await?,
        )
        .map_err(parse_err)?;
        Ok(s.snapshot_id)
    }

    async fn search_once(&self, q: &str) -> ProviderResult<Vec<RemoteTrack>> {
        if self.web() {
            let vars = pf::search_vars(q, SEARCH_LIMIT);
            return Ok(pf::search_tracks(&self.gql(pf::SEARCH_TRACKS, vars).await?));
        }
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("q", q)
            .append_pair("type", "track")
            .append_pair("limit", &SEARCH_LIMIT.to_string())
            .finish();
        let url = format!("{API}/search?{query}");
        parse_search(&self.get(&url).await?)
    }
}

impl MusicProvider for SpotifyProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Spotify
    }

    fn list_playlists(&self) -> BoxFuture<'_, ProviderResult<Vec<RemotePlaylist>>> {
        Box::pin(async move {
            if self.web() {
                return self.web_playlists().await;
            }
            let mut out = Vec::new();
            let mut next = Some(format!("{API}/me/playlists?limit=50"));
            while let Some(url) = next {
                let (lists, more) = parse_playlists_page(&self.get(&url).await?)?;
                out.extend(lists);
                next = more;
            }
            Ok(out)
        })
    }

    fn get_playlist_tracks<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFuture<'a, ProviderResult<Vec<RemoteTrack>>> {
        Box::pin(async move {
            if self.web() {
                return Ok(self
                    .web_entries(id)
                    .await?
                    .into_iter()
                    .filter_map(|e| e.track)
                    .collect());
            }
            let mut out = Vec::new();
            let mut next = Some(format!("{API}/playlists/{id}/items?limit={PAGE}"));
            while let Some(url) = next {
                let (tracks, more) = parse_items_page(&self.get(&url).await?)?;
                out.extend(tracks);
                next = more.filter(|_| out.len() < MAX_PLAYLIST_TRACKS);
            }
            Ok(out)
        })
    }

    fn search_tracks<'a>(
        &'a self,
        query: &'a TrackQuery,
        limit: usize,
    ) -> BoxFuture<'a, ProviderResult<Vec<RemoteTrack>>> {
        Box::pin(async move {
            // The web player's search has no `isrc:` filter.
            if let Some(isrc) = query.isrc.as_ref().filter(|_| !self.web()) {
                let found = self.search_once(&format!("isrc:{isrc}")).await?;
                if !found.is_empty() {
                    return Ok(found);
                }
            }
            let mut found = self.search_once(&filtered_query(query)).await?;
            if found.is_empty() {
                // Field filters are strict: retry with plain text.
                found = self
                    .search_once(&crate::matcher::search_text(query))
                    .await?;
            }
            found.truncate(limit.clamp(1, SEARCH_LIMIT));
            Ok(found)
        })
    }

    fn create_playlist<'a>(
        &'a self,
        name: &'a str,
        description: &'a str,
        public: bool,
    ) -> BoxFuture<'a, ProviderResult<String>> {
        Box::pin(async move {
            if self.web() {
                return self.web_create(name, description).await;
            }
            let body = json!({ "name": name, "description": description, "public": public });
            let answer = self
                .call(
                    reqwest::Method::POST,
                    &format!("{API}/me/playlists"),
                    Body::Json(body),
                )
                .await?;
            let created: Created = serde_json::from_str(&answer).map_err(parse_err)?;
            Ok(created.id)
        })
    }

    fn add_tracks<'a>(
        &'a self,
        playlist_id: &'a str,
        ids: &'a [String],
    ) -> BoxFuture<'a, ProviderResult<()>> {
        Box::pin(async move {
            if self.web() {
                return self.web_add(playlist_id, ids).await;
            }
            for batch in ids.chunks(ADD_BATCH) {
                let uris: Vec<String> = batch
                    .iter()
                    .map(|id| format!("spotify:track:{id}"))
                    .collect();
                self.call(
                    reqwest::Method::POST,
                    &format!("{API}/playlists/{playlist_id}/items"),
                    Body::Json(json!({ "uris": uris })),
                )
                .await?;
                // Gentle pace between batches.
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorize_url_has_pkce_scopes_and_loopback_ip() {
        let pkce = Pkce::from_verifier("v".repeat(50));
        let url = url::Url::parse(&authorize_url("CID", &pkce, "st")).unwrap();
        let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(q["client_id"], "CID");
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["code_challenge"], pkce.challenge);
        assert_eq!(q["redirect_uri"], "http://127.0.0.1:43210/callback");
        assert!(q["scope"].contains("playlist-modify-private"));
        assert_eq!(q["state"], "st");
    }

    #[test]
    fn playlist_items_read_item_or_the_old_track_field() {
        let body = r#"{
          "items": [
            {"added_at": "2026-01-01T00:00:00Z", "is_local": false,
             "item": {"id": "t1", "name": "Levitating (feat. DaBaby)", "type": "track",
                      "artists": [{"name": "Dua Lipa"}, {"name": "DaBaby"}],
                      "album": {"name": "Future Nostalgia", "images": [{"url": "https://i/1.jpg"}]},
                      "duration_ms": 203064}},
            {"is_local": false,
             "track": {"id": "t2", "name": "Old field", "type": "track", "artists": [], "duration_ms": 1000,
                       "external_ids": {"isrc": "GBAHT2000942"}}},
            {"is_local": true, "item": {"id": null, "name": "My file.mp3", "type": "track", "artists": []}},
            {"is_local": false, "item": {"id": "e1", "name": "A podcast", "type": "episode"}},
            {"is_local": false, "item": null}
          ],
          "next": "https://api.spotify.com/v1/playlists/p/items?offset=50&limit=50",
          "total": 5
        }"#;
        let (tracks, next) = parse_items_page(body).unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].id, "t1");
        assert_eq!(tracks[0].artists, ["Dua Lipa", "DaBaby"]);
        assert_eq!(tracks[0].album.as_deref(), Some("Future Nostalgia"));
        assert_eq!(tracks[0].thumbnail.as_deref(), Some("https://i/1.jpg"));
        assert_eq!(tracks[1].isrc.as_deref(), Some("GBAHT2000942"));
        assert!(next.unwrap().contains("offset=50"));
    }

    #[test]
    fn library_pages_are_read() {
        let tracks = r#"{"items": [
            {"added_at": "2026-01-01T00:00:00Z", "track": {"id": "t1", "name": "A", "type": "track",
              "artists": [{"name": "X"}], "duration_ms": 1000}},
            {"added_at": "2026-01-01T00:00:00Z", "track": null}
          ], "next": null}"#;
        let (t, next) = parse_saved_tracks_page(tracks).unwrap();
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].artists, ["X"]);
        assert!(next.is_none());

        let albums = r#"{"items": [{"added_at": "x", "album": {"id": "al1", "name": "Opera",
            "artists": [{"name": "Queen"}], "images": [{"url": "https://i/a.jpg"}]}}],
            "next": "https://api.spotify.com/v1/me/albums?offset=50"}"#;
        let (a, next) = parse_saved_albums_page(albums).unwrap();
        assert_eq!(a[0].id, "al1");
        assert_eq!(a[0].artists, ["Queen"]);
        assert_eq!(a[0].thumbnail.as_deref(), Some("https://i/a.jpg"));
        assert!(next.is_some());

        let artists = r#"{"artists": {"items": [{"id": "ar1", "name": "Queen", "images": []}],
            "next": null, "cursors": {"after": null}}}"#;
        let (ar, next) = parse_followed_artists_page(artists).unwrap();
        assert_eq!(ar[0].name, "Queen");
        assert!(next.is_none());

        let found = r#"{"albums": {"items": [{"id": "al9", "name": "Opera", "artists": [{"name": "Queen"}],
            "images": []}, null], "next": null}}"#;
        let al = parse_search_items(found, "album").unwrap();
        assert_eq!((al.len(), al[0].id.as_str()), (1, "al9"));
    }

    #[test]
    fn playlists_and_search_answers_are_read() {
        let lists = r#"{"items": [
            {"id": "p1", "name": "Para correr", "description": "", "images": null,
             "owner": {"display_name": "Yo"}, "items": {"total": 42}},
            {"id": "p2", "name": "Vieja", "description": "algo", "images": [{"url": "https://i/p2"}],
             "owner": null, "tracks": {"total": 7}},
            null
          ], "next": null}"#;
        let (lists, next) = parse_playlists_page(lists).unwrap();
        assert!(next.is_none());
        assert_eq!(lists.len(), 2);
        assert_eq!(lists[0].track_count, Some(42));
        assert_eq!(lists[0].description, None);
        assert_eq!(lists[1].track_count, Some(7));
        assert_eq!(lists[1].thumbnail.as_deref(), Some("https://i/p2"));

        let search = r#"{"tracks": {"items": [
            {"id": "s1", "name": "Bohemian Rhapsody - Remastered 2011", "type": "track",
             "artists": [{"name": "Queen"}], "duration_ms": 354320}
          ], "next": null}}"#;
        let found = parse_search(search).unwrap();
        assert_eq!(found[0].id, "s1");
        assert!(parse_search("{}").unwrap().is_empty());
    }

    #[test]
    fn filtered_query_uses_clean_title_and_main_artist() {
        let q = TrackQuery {
            title: "Instant Crush (Official Video) ft. Julian Casablancas".into(),
            artists: vec!["Daft Punk".into()],
            album: None,
            duration_ms: None,
            isrc: None,
        };
        assert_eq!(
            filtered_query(&q),
            "track:\"instant crush\" artist:\"daft punk\""
        );
    }
}
