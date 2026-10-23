//! Spotify's own web-player API, used with the web player session (free
//! accounts, no developer app): "pathfinder" GraphQL persisted queries for
//! reading and editing the library, and spclient playlist changes for
//! creating, renaming and re-covering playlists. The public Web API refuses
//! web-player tokens (HTTP 429), so this is the only way in without Premium.
//!
//! Operation names, hashes and variables come from the web player bundle
//! (`open.spotifycdn.com/cdn/build/web-player/*.js`); when Spotify rotates a
//! hash the request fails with a "PersistedQueryNotFound" error.

use serde_json::{Value, json};

use crate::provider::{ProviderError, ProviderResult, RemoteKind, RemotePlaylist, RemoteTrack};
use crate::spotify::RemoteItem;

pub const PATHFINDER: &str = "https://api-partner.spotify.com/pathfinder/v2/query";
pub const SPCLIENT: &str = "https://spclient.wg.spotify.com";
pub const IMAGE_UPLOAD: &str = "https://image-upload.spotify.com/v4/playlist";

/// A persisted GraphQL operation.
#[derive(Debug, Clone, Copy)]
pub struct Op {
    pub name: &'static str,
    pub hash: &'static str,
}

const fn op(name: &'static str, hash: &'static str) -> Op {
    Op { name, hash }
}

pub const PROFILE: Op = op(
    "profileAttributes",
    "08ffb4730af3746e04a8301396f20875dbbce10c75243803091a9274eacc8ac0",
);
pub const LIBRARY: Op = op(
    "libraryV3",
    "390c78e5b951029bad359785e69b07b536a509c581cbcd0aded5e5067f187455",
);
pub const LIBRARY_TRACKS: Op = op(
    "fetchLibraryTracks",
    "087278b20b743578a6262c2b0b4bcd20d879c503cc359a2285baf083ef944240",
);
pub const PLAYLIST_CONTENTS: Op = op(
    "fetchPlaylistContents",
    "8964e8eafb21aa992a7d951d256d83285c04be2105d209262901de70cb97584a",
);
pub const ADD_TO_LIBRARY: Op = op(
    "addToLibrary",
    "1ad0d40b3c09660d818b9e770eb1e84745dfbe941df159a64f8772b6fa2bfc3a",
);
pub const REMOVE_FROM_LIBRARY: Op = op(
    "removeFromLibrary",
    "1ad0d40b3c09660d818b9e770eb1e84745dfbe941df159a64f8772b6fa2bfc3a",
);
pub const ADD_TO_PLAYLIST: Op = op(
    "addToPlaylist",
    "47b2a1234b17748d332dd0431534f22450e9ecbb3d5ddcdacbd83368636a0990",
);
pub const REMOVE_FROM_PLAYLIST: Op = op(
    "removeFromPlaylist",
    "47b2a1234b17748d332dd0431534f22450e9ecbb3d5ddcdacbd83368636a0990",
);
pub const MOVE_IN_PLAYLIST: Op = op(
    "moveItemsInPlaylist",
    "47b2a1234b17748d332dd0431534f22450e9ecbb3d5ddcdacbd83368636a0990",
);
/// The web player's home page: its sections ("Made for you", "Your top
/// mixes"...) with what each one shows.
pub const HOME: Op = op(
    "home",
    "5fb7da7a03ee2776c0670856609cb85a189a3cecc36cc160b91cde79063b9cf1",
);
/// The listener's most played artists and songs (the profile page's "Top
/// artists this month"), by `SHORT_TERM`, `MID_TERM` or `LONG_TERM`.
pub const USER_TOP: Op = op(
    "userTopContent",
    "61b7353d3625780022dbc63d459eb64cd609e7e5e2a820f9160d65030efe2e15",
);
pub const SEARCH_TRACKS: Op = op(
    "searchTracks",
    "b02683192a98dde7966b5e6655a79eeb62713eab703eda9902c932818dd52751",
);
pub const SEARCH_ALBUMS: Op = op(
    "searchAlbums",
    "202cb3305e31e5a0767ba7925f28bd728cf8f8b0217e6da43909056071cd70e9",
);
pub const SEARCH_ARTISTS: Op = op(
    "searchArtists",
    "7bf95d754fdbe32c8b161fbbe54d1ae50974900df4dce4c8f1afcbcad153224d",
);

/// The request body of a persisted query.
pub fn request(op: Op, variables: Value) -> Value {
    json!({
        "variables": variables,
        "operationName": op.name,
        "extensions": { "persistedQuery": { "version": 1, "sha256Hash": op.hash } },
    })
}

pub fn library_vars(filter: &str, offset: usize, limit: usize) -> Value {
    json!({
        "filters": [filter],
        "order": null,
        "textFilter": null,
        "features": [],
        "limit": limit,
        "offset": offset,
        "flatten": true,
        "folderUri": null,
        "includeFoldersWhenFlattening": false,
    })
}

pub fn home_vars(time_zone: &str, items: usize) -> Value {
    json!({
        "homeEndUserIntegration": "INTEGRATION_WEB_PLAYER",
        "timeZone": time_zone,
        "sp_t": "",
        "facet": "",
        "sectionItemsLimit": items,
        "includeEpisodeContentRatingsV2": false,
    })
}

pub fn top_vars(range: &str, limit: usize) -> Value {
    let input = json!({ "offset": 0, "limit": limit, "sortBy": "AFFINITY", "timeRange": range });
    json!({
        "includeTopArtists": true,
        "topArtistsInput": input,
        "includeTopTracks": true,
        "topTracksInput": input,
    })
}

pub fn search_vars(term: &str, limit: usize) -> Value {
    json!({
        "searchTerm": term,
        "offset": 0,
        "limit": limit,
        "numberOfTopResults": 5,
        "includeAudiobooks": false,
        "includePreReleases": false,
        "includeAlbumPreReleases": false,
        "includeAuthors": false,
        "includeEpisodeContentRatingsV2": false,
    })
}

/// Where new or moved items go in a playlist.
pub fn position_bottom() -> Value {
    json!({ "moveType": "BOTTOM_OF_PLAYLIST", "fromUid": null })
}

pub fn position_before(uid: Option<&str>) -> Value {
    match uid {
        Some(uid) => json!({ "moveType": "BEFORE_UID", "fromUid": uid }),
        None => position_bottom(),
    }
}

// ------------------------------------------------------------------ parsing

fn parse_json(body: &str) -> ProviderResult<Value> {
    serde_json::from_str(body)
        .map_err(|e| ProviderError::Other(format!("unexpected Spotify answer: {e}")))
}

/// The `data` of a GraphQL answer, or its first error.
pub fn data(body: &str) -> ProviderResult<Value> {
    let mut v = parse_json(body)?;
    let data = v.get_mut("data").map(Value::take).unwrap_or(Value::Null);
    if data.is_null() {
        let message = v
            .pointer("/errors/0/message")
            .and_then(Value::as_str)
            .unwrap_or("no data");
        return Err(ProviderError::Other(format!("Spotify: {message}")));
    }
    Ok(data)
}

fn text(v: &Value, pointer: &str) -> Option<String> {
    v.pointer(pointer)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// `spotify:track:abc` → `abc`.
pub fn id_of(uri: &str) -> &str {
    uri.rsplit(':').next().unwrap_or(uri)
}

fn first_image(v: &Value, pointer: &str) -> Option<String> {
    v.pointer(pointer)?
        .as_array()?
        .iter()
        // The largest source is usually last; any works as a thumbnail.
        .find_map(|s| s.get("url").and_then(Value::as_str))
        .map(str::to_owned)
}

/// The widest source (playlist covers are shown big and imported as files).
fn largest_image(v: &Value, pointer: &str) -> Option<String> {
    v.pointer(pointer)?
        .as_array()?
        .iter()
        .filter_map(|s| {
            let url = s.get("url").and_then(Value::as_str)?;
            Some((s.get("width").and_then(Value::as_u64).unwrap_or(0), url))
        })
        .max_by_key(|(w, _)| *w)
        .map(|(_, url)| url.to_owned())
}

fn artist_names(v: &Value) -> Vec<String> {
    v.pointer("/artists/items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|a| text(a, "/profile/name").or_else(|| text(a, "/name")))
                .collect()
        })
        .unwrap_or_default()
}

/// A track object (`__typename: "Track"`); anything else (episodes, local
/// files, unavailable items) is skipped.
pub fn track(v: &Value) -> Option<RemoteTrack> {
    if v.get("__typename").and_then(Value::as_str) != Some("Track") {
        return None;
    }
    let uri = text(v, "/uri")?;
    Some(RemoteTrack {
        id: id_of(&uri).to_owned(),
        title: text(v, "/name")?,
        artists: artist_names(v),
        album: text(v, "/albumOfTrack/name"),
        duration_ms: v
            .pointer("/trackDuration/totalMilliseconds")
            .or_else(|| v.pointer("/duration/totalMilliseconds"))
            .and_then(Value::as_u64),
        isrc: None,
        kind: RemoteKind::Song,
        thumbnail: first_image(v, "/albumOfTrack/coverArt/sources"),
    })
}

/// A page of paged items: the items and whether more exist after them.
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: usize,
}

fn total(v: &Value) -> usize {
    v.get("totalCount").and_then(Value::as_u64).unwrap_or(0) as usize
}

/// `fetchLibraryTracks`: "Liked Songs".
pub fn library_tracks(data: &Value) -> Page<RemoteTrack> {
    let page = data.pointer("/me/library/tracks").unwrap_or(&Value::Null);
    let items = page
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|i| track(&with_uri(i.get("track")?)))
                .collect()
        })
        .unwrap_or_default();
    Page {
        items,
        total: total(page),
    }
}

/// A playlist item: its uid (needed to remove or move it) and the track.
#[derive(Debug, Clone)]
pub struct Entry {
    pub uid: String,
    pub track: Option<RemoteTrack>,
}

/// `fetchPlaylistContents`.
pub fn playlist_entries(data: &Value) -> ProviderResult<Page<Entry>> {
    let list = data.get("playlistV2").unwrap_or(&Value::Null);
    match list.get("__typename").and_then(Value::as_str) {
        Some("Playlist") => {}
        Some("NotFound") => {
            return Err(ProviderError::Other("Spotify: playlist not found".into()));
        }
        _ => {
            let message = text(list, "/message").unwrap_or_else(|| "no playlist".into());
            return Err(ProviderError::Other(format!("Spotify: {message}")));
        }
    }
    let content = list.get("content").unwrap_or(&Value::Null);
    let items = content
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|i| {
                    Some(Entry {
                        uid: text(i, "/uid")?,
                        track: i.pointer("/itemV2/data").and_then(track),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Page {
        items,
        total: total(content),
    })
}

/// The `data` of a `{ _uri, data }` wrapper, with the uri filled in from the
/// wrapper when the object lacks it.
fn with_uri(wrapper: &Value) -> Value {
    let mut d = wrapper.get("data").cloned().unwrap_or(Value::Null);
    if d.get("uri").is_none()
        && let (Some(obj), Some(uri)) = (d.as_object_mut(), text(wrapper, "/_uri"))
    {
        obj.insert("uri".into(), Value::String(uri));
    }
    d
}

/// The objects of the library items.
fn library_items(data: &Value) -> (Vec<Value>, usize) {
    let page = data.pointer("/me/libraryV3").unwrap_or(&Value::Null);
    let items = page
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|i| i.get("item").map(with_uri))
                .collect()
        })
        .unwrap_or_default();
    (items, total(page))
}

/// `libraryV3` with the "Playlists" filter.
pub fn library_playlists(data: &Value) -> Page<RemotePlaylist> {
    let (items, total) = library_items(data);
    let items = items
        .iter()
        .filter(|d| d.get("__typename").and_then(Value::as_str) == Some("Playlist"))
        .filter_map(|d| {
            let uri = text(d, "/uri")?;
            Some(RemotePlaylist {
                id: id_of(&uri).to_owned(),
                title: text(d, "/name")?,
                description: text(d, "/description"),
                track_count: None,
                thumbnail: largest_image(d, "/images/items/0/sources"),
                owner: text(d, "/ownerV2/data/name"),
            })
        })
        .collect();
    Page { items, total }
}

fn album_item(d: &Value) -> Option<RemoteItem> {
    let uri = text(d, "/uri")?;
    Some(RemoteItem {
        id: id_of(&uri).to_owned(),
        name: text(d, "/name")?,
        artists: artist_names(d),
        thumbnail: first_image(d, "/coverArt/sources"),
    })
}

fn artist_item(d: &Value) -> Option<RemoteItem> {
    let uri = text(d, "/uri")?;
    Some(RemoteItem {
        id: id_of(&uri).to_owned(),
        name: text(d, "/profile/name")?,
        artists: Vec::new(),
        thumbnail: first_image(d, "/visuals/avatarImage/sources"),
    })
}

/// `libraryV3` with the "Albums" or "Artists" filter.
pub fn library_entities(data: &Value, kind: &str) -> Page<RemoteItem> {
    let (items, total) = library_items(data);
    let items = items
        .iter()
        .filter(|d| d.get("__typename").and_then(Value::as_str) == Some(kind))
        .filter_map(|d| {
            if kind == "Album" {
                album_item(d)
            } else {
                artist_item(d)
            }
        })
        .collect();
    Page { items, total }
}

/// Search results: `searchV2.<list>.items[]`, each item's object under
/// `item.data` (tracks) or `data`.
fn search_objects<'a>(data: &'a Value, list: &str) -> Vec<&'a Value> {
    data.pointer(&format!("/searchV2/{list}/items"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|i| i.pointer("/item/data").or_else(|| i.get("data")))
                .collect()
        })
        .unwrap_or_default()
}

pub fn search_tracks(data: &Value) -> Vec<RemoteTrack> {
    search_objects(data, "tracksV2")
        .into_iter()
        .filter_map(track)
        .collect()
}

pub fn search_albums(data: &Value) -> Vec<RemoteItem> {
    search_objects(data, "albumsV2")
        .into_iter()
        .filter_map(album_item)
        .collect()
}

pub fn search_artists(data: &Value) -> Vec<RemoteItem> {
    search_objects(data, "artists")
        .into_iter()
        .filter_map(artist_item)
        .collect()
}

/// One thing a home section shows.
#[derive(Debug, Clone, PartialEq, serde::Serialize, specta::Type)]
pub struct HomeItem {
    /// `playlist`, `album` or `artist`.
    pub kind: String,
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub image: Option<String>,
}

/// A section of the web player's home page.
#[derive(Debug, Clone, PartialEq, serde::Serialize, specta::Type)]
pub struct HomeSection {
    pub title: String,
    pub items: Vec<HomeItem>,
}

fn home_item(d: &Value) -> Option<HomeItem> {
    let kind = match d.get("__typename").and_then(Value::as_str)? {
        "Playlist" => "playlist",
        "Album" => "album",
        "Artist" => "artist",
        _ => return None,
    };
    let uri = text(d, "/uri")?;
    let name = text(d, "/name").or_else(|| text(d, "/profile/name"))?;
    let subtitle = match kind {
        "playlist" => text(d, "/description")
            .map(|s| strip_tags(&s))
            .or_else(|| text(d, "/ownerV2/data/name"))
            .unwrap_or_default(),
        "album" => artist_names(d).join(", "),
        _ => String::new(),
    };
    let image = first_image(d, "/images/items/0/sources")
        .or_else(|| first_image(d, "/coverArt/sources"))
        .or_else(|| first_image(d, "/visuals/avatarImage/sources"));
    Some(HomeItem {
        kind: kind.to_owned(),
        id: id_of(&uri).to_owned(),
        name,
        subtitle,
        image,
    })
}

/// Descriptions come with links (`<a href=…>Artist</a>`): only their text.
fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut inside = false;
    for c in s.chars() {
        match c {
            '<' => inside = true,
            '>' => inside = false,
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&#x27;", "'")
        .replace("&quot;", "\"")
}

/// `home`: the sections with a title and something playable in them.
pub fn home_sections(data: &Value) -> Vec<HomeSection> {
    data.pointer("/home/sectionContainer/sections/items")
        .and_then(Value::as_array)
        .map(|sections| {
            sections
                .iter()
                .filter_map(|s| {
                    let title = text(s, "/data/title/text")
                        .or_else(|| text(s, "/data/title/translatedBaseText"))?;
                    let items: Vec<HomeItem> = s
                        .pointer("/sectionItems/items")?
                        .as_array()?
                        .iter()
                        .filter_map(|i| i.pointer("/content/data"))
                        .filter_map(home_item)
                        .collect();
                    (!items.is_empty()).then_some(HomeSection { title, items })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `userTopContent`: most played artists and songs, most played first.
pub fn top_content(data: &Value) -> (Vec<RemoteItem>, Vec<RemoteTrack>) {
    let items = |list: &str| -> Vec<Value> {
        data.pointer(&format!("/me/profile/{list}/items"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|i| i.get("data").cloned()).collect())
            .unwrap_or_default()
    };
    let artists = items("topArtists")
        .iter()
        .filter(|d| d.get("__typename").and_then(Value::as_str) == Some("Artist"))
        .filter_map(artist_item)
        .collect();
    let tracks = items("topTracks").iter().filter_map(track).collect();
    (artists, tracks)
}

/// `profileAttributes`: (username, display name).
pub fn profile(data: &Value) -> ProviderResult<(String, String)> {
    let username = text(data, "/me/profile/username").ok_or(ProviderError::NotSignedIn)?;
    let name = text(data, "/me/profile/name").unwrap_or_else(|| username.clone());
    Ok((username, name))
}

// ------------------------------------------------------------ spclient bodies

/// A playlist change that sets list attributes (name, description, picture).
pub fn attributes_change(values: Value) -> Value {
    json!({
        "deltas": [{
            "ops": [{
                "kind": "UPDATE_LIST_ATTRIBUTES",
                "updateListAttributes": { "newAttributes": { "values": values, "noValue": [] } },
            }],
            "info": { "source": { "client": "WEBPLAYER" } },
        }],
        "wantResultingRevisions": false,
        "wantSyncResult": false,
        "nonces": [],
    })
}

/// Body of `POST /playlist/v2/playlist`: a new playlist with this name.
pub fn create_body(name: &str, description: &str) -> Value {
    let mut values = json!({ "name": name, "formatAttributes": [], "pictureSize": [] });
    if !description.is_empty() {
        values["description"] = Value::String(description.to_owned());
    }
    json!({
        "ops": [{
            "kind": "UPDATE_LIST_ATTRIBUTES",
            "updateListAttributes": { "newAttributes": { "values": values, "noValue": [] } },
        }],
    })
}

/// Adds a playlist at the top of the user's list of playlists (rootlist).
pub fn rootlist_add(uri: &str, now_ms: u64) -> Value {
    json!({
        "deltas": [{
            "ops": [{
                "kind": "ADD",
                "add": {
                    "items": [{
                        "uri": uri,
                        "attributes": {
                            "timestamp": now_ms.to_string(),
                            "formatAttributes": [],
                            "availableSignals": [],
                        },
                    }],
                    "addFirst": true,
                },
            }],
            "info": { "source": { "client": "WEBPLAYER" } },
        }],
        "wantResultingRevisions": false,
        "wantSyncResult": false,
        "nonces": [],
    })
}

/// The uri in the answer to a playlist creation.
pub fn created_uri(body: &str) -> ProviderResult<String> {
    text(&parse_json(body)?, "/uri")
        .ok_or_else(|| ProviderError::Other("Spotify did not return the new playlist".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track_json(id: &str, name: &str) -> Value {
        json!({
            "__typename": "Track",
            "uri": format!("spotify:track:{id}"),
            "name": name,
            "trackDuration": { "totalMilliseconds": 201000 },
            "albumOfTrack": {
                "name": "Album",
                "coverArt": { "sources": [{ "url": "https://i.scdn.co/image/a", "width": 64 }] },
            },
            "artists": { "items": [{ "profile": { "name": "Artist" } }] },
        })
    }

    #[test]
    fn requests_carry_the_persisted_query() {
        let body = request(PROFILE, json!({}));
        assert_eq!(body["operationName"], "profileAttributes");
        assert_eq!(
            body["extensions"]["persistedQuery"]["sha256Hash"],
            PROFILE.hash
        );
    }

    #[test]
    fn graphql_errors_become_provider_errors() {
        let e = data(r#"{"data":null,"errors":[{"message":"PersistedQueryNotFound"}]}"#);
        assert!(
            e.unwrap_err()
                .to_string()
                .contains("PersistedQueryNotFound")
        );
        assert!(data(r#"{"data":{"me":{}}}"#).is_ok());
    }

    #[test]
    fn tracks_are_read_and_other_items_skipped() {
        let t = track(&track_json("abc", "Song")).unwrap();
        assert_eq!(t.id, "abc");
        assert_eq!(t.title, "Song");
        assert_eq!(t.artists, vec!["Artist"]);
        assert_eq!(t.album.as_deref(), Some("Album"));
        assert_eq!(t.duration_ms, Some(201_000));
        assert_eq!(t.thumbnail.as_deref(), Some("https://i.scdn.co/image/a"));
        assert!(
            track(&json!({ "__typename": "Episode", "uri": "spotify:episode:x", "name": "E" }))
                .is_none()
        );
    }

    #[test]
    fn home_sections_keep_titles_and_playable_items() {
        let d = json!({ "home": { "sectionContainer": { "sections": { "items": [
            { "data": { "__typename": "HomeGenericSectionData", "title": { "text": "Hecho para ti" } },
              "sectionItems": { "items": [
                { "content": { "data": { "__typename": "Playlist", "uri": "spotify:playlist:37i9a",
                    "name": "Daily Mix 1", "description": "Con <a href=\"x\">Morat</a> &amp; más",
                    "images": { "items": [{ "sources": [{ "url": "https://i/1" }] }] } } } },
                { "content": { "data": { "__typename": "Episode", "uri": "spotify:episode:e" } } },
              ] } },
            { "data": { "__typename": "HomeShortsSectionData" }, "sectionItems": { "items": [] } },
        ] } } } });
        let s = home_sections(&d);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].title, "Hecho para ti");
        assert_eq!(s[0].items.len(), 1);
        let i = &s[0].items[0];
        assert_eq!((i.kind.as_str(), i.id.as_str()), ("playlist", "37i9a"));
        assert_eq!(i.subtitle, "Con Morat & más");
        assert_eq!(i.image.as_deref(), Some("https://i/1"));
    }

    #[test]
    fn top_artists_and_songs() {
        let d = json!({ "me": { "profile": {
            "topArtists": { "totalCount": 2, "items": [
                { "data": { "__typename": "Artist", "uri": "spotify:artist:a1",
                            "profile": { "name": "Uno" } } },
                { "data": { "__typename": "NotFound" } },
            ] },
            "topTracks": { "totalCount": 1, "items": [{ "data": track_json("t1", "Song") }] },
        } } });
        let (artists, tracks) = top_content(&d);
        assert_eq!(artists.len(), 1);
        assert_eq!(
            (artists[0].id.as_str(), artists[0].name.as_str()),
            ("a1", "Uno")
        );
        assert_eq!(tracks[0].title, "Song");
        assert_eq!(
            top_vars("SHORT_TERM", 50)["topArtistsInput"]["timeRange"],
            "SHORT_TERM"
        );
    }

    #[test]
    fn liked_songs_page() {
        let d = json!({ "me": { "library": { "tracks": {
            "totalCount": 2,
            "items": [
                { "track": { "_uri": "spotify:track:a", "data": track_json("a", "A") } },
                { "track": { "_uri": "spotify:track:b", "data": { "__typename": "NotFound" } } },
            ],
        } } } });
        let page = library_tracks(&d);
        assert_eq!(page.total, 2);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].id, "a");
    }

    #[test]
    fn playlist_entries_keep_uids() {
        let d = json!({ "playlistV2": {
            "__typename": "Playlist",
            "content": { "totalCount": 1, "items": [
                { "uid": "u1", "itemV2": { "__typename": "TrackResponseWrapper", "data": track_json("x", "X") } },
            ] },
        } });
        let page = playlist_entries(&d).unwrap();
        assert_eq!(page.items[0].uid, "u1");
        assert_eq!(page.items[0].track.as_ref().unwrap().id, "x");
        let missing = json!({ "playlistV2": { "__typename": "NotFound" } });
        assert!(playlist_entries(&missing).is_err());
    }

    #[test]
    fn library_lists_playlists_albums_and_artists() {
        let d = json!({ "me": { "libraryV3": { "totalCount": 4, "items": [
            { "item": { "_uri": "spotify:playlist:p1", "data": {
                "__typename": "Playlist", "name": "Mix", "description": "",
                "images": { "items": [{ "sources": [{ "url": "https://img/p" }] }] },
                "ownerV2": { "data": { "name": "Me" } },
            } } },
            { "item": { "_uri": "spotify:collection:tracks", "data": { "__typename": "PseudoPlaylist", "name": "Liked" } } },
            { "item": { "_uri": "spotify:album:al", "data": {
                "__typename": "Album", "name": "Record",
                "artists": { "items": [{ "profile": { "name": "Band" } }] },
                "coverArt": { "sources": [{ "url": "https://img/a" }] },
            } } },
            { "item": { "_uri": "spotify:artist:ar", "data": {
                "__typename": "Artist", "profile": { "name": "Band" },
                "visuals": { "avatarImage": { "sources": [{ "url": "https://img/b" }] } },
            } } },
        ] } } });
        let lists = library_playlists(&d);
        assert_eq!(lists.items.len(), 1);
        assert_eq!(lists.items[0].id, "p1");
        assert_eq!(lists.items[0].description, None);
        assert_eq!(lists.items[0].owner.as_deref(), Some("Me"));
        assert_eq!(lists.items[0].thumbnail.as_deref(), Some("https://img/p"));
        let albums = library_entities(&d, "Album");
        assert_eq!(albums.items[0].id, "al");
        assert_eq!(albums.items[0].artists, vec!["Band"]);
        let artists = library_entities(&d, "Artist");
        assert_eq!(artists.items[0].name, "Band");
        assert_eq!(artists.items[0].thumbnail.as_deref(), Some("https://img/b"));
    }

    #[test]
    fn search_results() {
        let d = json!({ "searchV2": {
            "tracksV2": { "items": [{ "item": { "data": track_json("t", "T") } }] },
            "albumsV2": { "items": [{ "data": { "__typename": "Album", "uri": "spotify:album:a", "name": "A" } }] },
        } });
        assert_eq!(search_tracks(&d)[0].id, "t");
        assert_eq!(search_albums(&d)[0].id, "a");
        assert!(search_artists(&d).is_empty());
    }

    #[test]
    fn profile_and_created_uri() {
        let d = json!({ "me": { "profile": { "username": "u1", "name": "Ana" } } });
        assert_eq!(profile(&d).unwrap(), ("u1".into(), "Ana".into()));
        assert!(profile(&json!({ "me": null })).is_err());
        assert_eq!(
            created_uri(r#"{"uri":"spotify:playlist:new","revision":"x"}"#).unwrap(),
            "spotify:playlist:new"
        );
    }

    #[test]
    fn positions() {
        assert_eq!(position_before(None)["moveType"], "BOTTOM_OF_PLAYLIST");
        assert_eq!(position_before(Some("u"))["fromUid"], "u");
    }

    #[test]
    fn playlist_covers_use_the_widest_source() {
        let d = json!({ "images": { "items": [{ "sources": [
            { "url": "https://img/s", "width": 60 },
            { "url": "https://img/l", "width": 640 },
            { "url": "https://img/m", "width": 300 }
        ] }] } });
        assert_eq!(
            largest_image(&d, "/images/items/0/sources").as_deref(),
            Some("https://img/l")
        );
    }
}
