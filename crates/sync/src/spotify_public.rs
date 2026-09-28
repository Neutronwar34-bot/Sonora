//! Spotify without the Web API (docs/tasks/fase-3.md, T3.3b): public
//! playlists read from their embed page, which needs no account, no
//! developer app and no Premium. The page lists at most 100 tracks, with
//! title, artists and duration (no album). Read-only: exports to Spotify go
//! through a playlist file and a free importer instead.

use serde::Deserialize;

use crate::provider::{
    BoxFuture, MusicProvider, ProviderError, ProviderId, ProviderResult, RemoteKind,
    RemotePlaylist, RemoteTrack, TrackQuery,
};

/// Tracks the embed page shows at most.
pub const EMBED_LIMIT: usize = 100;

const EMBED_URL: &str = "https://open.spotify.com/embed/playlist/";
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
(KHTML, like Gecko) Chrome/140.0 Safari/537.36";

/// Playlist id from a link or URI: `https://open.spotify.com/playlist/<id>?si=…`,
/// `https://open.spotify.com/intl-es/playlist/<id>`, `spotify:playlist:<id>` or the id.
pub fn playlist_id(link: &str) -> Option<String> {
    let text = link.trim();
    let valid =
        |id: &str| (16..=40).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric());
    if let Some(id) = text.strip_prefix("spotify:playlist:") {
        return valid(id).then(|| id.to_owned());
    }
    if valid(text) {
        return Some(text.to_owned());
    }
    let url = url::Url::parse(text).ok()?;
    if !url.host_str()?.ends_with("spotify.com") {
        return None;
    }
    let mut segments = url.path_segments()?;
    segments.find(|s| *s == "playlist")?;
    let id = segments.next()?;
    valid(id).then(|| id.to_owned())
}

#[derive(Debug, Deserialize)]
struct NextData {
    props: Props,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Props {
    page_props: PageProps,
}

#[derive(Debug, Deserialize)]
struct PageProps {
    state: State,
}

#[derive(Debug, Deserialize)]
struct State {
    data: Data,
}

#[derive(Debug, Deserialize)]
struct Data {
    entity: Entity,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entity {
    id: String,
    name: String,
    subtitle: Option<String>,
    #[serde(default)]
    track_list: Vec<EmbedTrack>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmbedTrack {
    uri: String,
    title: String,
    subtitle: Option<String>,
    duration: Option<u64>,
    entity_type: Option<String>,
}

/// A public playlist as read from its embed page.
#[derive(Debug, Clone, PartialEq)]
pub struct PublicPlaylist {
    pub playlist: RemotePlaylist,
    pub tracks: Vec<RemoteTrack>,
    /// The page stopped at [`EMBED_LIMIT`]: the playlist may have more.
    pub maybe_truncated: bool,
}

/// Reads the `__NEXT_DATA__` JSON of an embed page.
pub fn parse_embed(html: &str) -> ProviderResult<PublicPlaylist> {
    const START: &str = r#"<script id="__NEXT_DATA__" type="application/json">"#;
    let json = html
        .split_once(START)
        .and_then(|(_, rest)| rest.split_once("</script>"))
        .map(|(json, _)| json)
        .ok_or_else(|| ProviderError::Other("no playlist data in the page".into()))?;
    let data: NextData = serde_json::from_str(json)
        .map_err(|e| ProviderError::Other(format!("unexpected Spotify page: {e}")))?;
    let e = data.props.page_props.state.data.entity;
    let maybe_truncated = e.track_list.len() >= EMBED_LIMIT;
    let tracks: Vec<RemoteTrack> = e
        .track_list
        .into_iter()
        .filter(|t| t.entity_type.as_deref().is_none_or(|k| k == "track"))
        .filter_map(|t| {
            let id = t.uri.strip_prefix("spotify:track:")?.to_owned();
            Some(RemoteTrack {
                id,
                title: t.title,
                artists: t
                    .subtitle
                    .map(|s| {
                        s.split(", ")
                            .map(|a| a.trim().to_owned())
                            .filter(|a| !a.is_empty())
                            .collect()
                    })
                    .unwrap_or_default(),
                album: None,
                duration_ms: t.duration,
                isrc: None,
                kind: RemoteKind::Song,
                thumbnail: None,
            })
        })
        .collect();
    Ok(PublicPlaylist {
        playlist: RemotePlaylist {
            id: e.id,
            title: e.name,
            description: None,
            track_count: Some(tracks.len() as u32),
            thumbnail: None,
            owner: e.subtitle,
        },
        tracks,
        maybe_truncated,
    })
}

/// Downloads and reads a public playlist from its link.
pub async fn fetch(http: &reqwest::Client, link: &str) -> ProviderResult<PublicPlaylist> {
    let id = playlist_id(link)
        .ok_or_else(|| ProviderError::Other("not a Spotify playlist link".into()))?;
    let res = http
        .get(format!("{EMBED_URL}{id}"))
        .header("User-Agent", USER_AGENT)
        .header("Accept-Language", "en")
        .send()
        .await
        .map_err(|e| ProviderError::Other(e.to_string()))?;
    match res.status().as_u16() {
        200 => {}
        404 => {
            return Err(ProviderError::Other(
                "the playlist is private or does not exist".into(),
            ));
        }
        429 => return Err(ProviderError::RateLimited(60)),
        s => return Err(ProviderError::Other(format!("Spotify HTTP {s}"))),
    }
    let html = res
        .text()
        .await
        .map_err(|e| ProviderError::Other(e.to_string()))?;
    parse_embed(&html)
}

/// Read-only provider over public playlists: `get_playlist_tracks` takes a
/// link or id; writing is not possible without the Web API.
pub struct SpotifyPublic {
    http: reqwest::Client,
}

impl SpotifyPublic {
    pub fn new(http: reqwest::Client) -> Self {
        Self { http }
    }
}

fn read_only() -> ProviderError {
    ProviderError::Forbidden("public Spotify playlists are read-only".into())
}

impl MusicProvider for SpotifyPublic {
    fn id(&self) -> ProviderId {
        ProviderId::Spotify
    }

    /// Public playlists have no "library": the user pastes a link instead.
    fn list_playlists(&self) -> BoxFuture<'_, ProviderResult<Vec<RemotePlaylist>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn get_playlist_tracks<'a>(
        &'a self,
        id: &'a str,
    ) -> BoxFuture<'a, ProviderResult<Vec<RemoteTrack>>> {
        Box::pin(async move { Ok(fetch(&self.http, id).await?.tracks) })
    }

    fn search_tracks<'a>(
        &'a self,
        _query: &'a TrackQuery,
        _limit: usize,
    ) -> BoxFuture<'a, ProviderResult<Vec<RemoteTrack>>> {
        Box::pin(async { Err(read_only()) })
    }

    fn create_playlist<'a>(
        &'a self,
        _name: &'a str,
        _description: &'a str,
        _public: bool,
    ) -> BoxFuture<'a, ProviderResult<String>> {
        Box::pin(async { Err(read_only()) })
    }

    fn add_tracks<'a>(
        &'a self,
        _playlist_id: &'a str,
        _ids: &'a [String],
    ) -> BoxFuture<'a, ProviderResult<()>> {
        Box::pin(async { Err(read_only()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_in_every_shape_give_the_id() {
        let id = "37i9dQZF1DXcBWIGoYBM5M";
        for link in [
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc123",
            "https://open.spotify.com/intl-es/playlist/37i9dQZF1DXcBWIGoYBM5M",
            " spotify:playlist:37i9dQZF1DXcBWIGoYBM5M ",
            "37i9dQZF1DXcBWIGoYBM5M",
        ] {
            assert_eq!(playlist_id(link).as_deref(), Some(id), "{link}");
        }
        assert_eq!(
            playlist_id("https://open.spotify.com/album/37i9dQZF1DXcBWIGoYBM5M"),
            None
        );
        assert_eq!(
            playlist_id("https://evil.example/playlist/37i9dQZF1DXcBWIGoYBM5M"),
            None
        );
        assert_eq!(playlist_id("hola"), None);
    }

    #[test]
    fn embed_page_gives_tracks_with_artists() {
        let html = r#"<html><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{
            "type":"playlist","id":"37i9dQZF1DX4UtSsGT1Sbe","name":"All Out 80s","subtitle":"Spotify",
            "trackList":[
              {"uri":"spotify:track:5ChkMS8OtdzJeqyybCc9R5","title":"Billie Jean","subtitle":"Michael Jackson","duration":293826,"entityType":"track"},
              {"uri":"spotify:track:abc","title":"Under Pressure","subtitle":"Queen, David Bowie","duration":248440,"entityType":"track"},
              {"uri":"spotify:episode:ep1","title":"A podcast","subtitle":"Someone","duration":1,"entityType":"episode"}
            ]}}}}}}</script></html>"#;
        let p = parse_embed(html).unwrap();
        assert_eq!(p.playlist.title, "All Out 80s");
        assert_eq!(p.playlist.owner.as_deref(), Some("Spotify"));
        assert_eq!(p.tracks.len(), 2);
        assert_eq!(p.tracks[0].id, "5ChkMS8OtdzJeqyybCc9R5");
        assert_eq!(p.tracks[1].artists, ["Queen", "David Bowie"]);
        assert_eq!(p.tracks[1].duration_ms, Some(248_440));
        assert!(!p.maybe_truncated);
        assert!(parse_embed("<html>no data</html>").is_err());
    }

    /// Real network: `cargo test -p sonora-sync -- --ignored`.
    #[tokio::test]
    #[ignore = "network"]
    async fn real_public_playlist_is_read() {
        let p = fetch(
            &reqwest::Client::new(),
            "https://open.spotify.com/playlist/37i9dQZF1DX4UtSsGT1Sbe",
        )
        .await
        .unwrap();
        assert!(p.tracks.len() >= 50, "{}", p.tracks.len());
        assert!(p.tracks.iter().all(|t| !t.artists.is_empty()));
    }
}
