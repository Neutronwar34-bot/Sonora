//! Artist, discography, album and playlist pages (`browse` endpoint).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sonora_common::{
    Album, AlbumKind, AlbumRef, AlbumSummary, Artist, ArtistRef, BrowseLink, Playlist, ShelfItem,
    Thumb, Track, WatchSeed,
};
use specta::Type;

use crate::nav::{arr, find_key, runs_text};
use crate::parse::items::{album_kind, best_thumb, parse_list_item, parse_two_row};
use crate::parse::runs::{parse_runs, type_label};
use crate::{nav, nav_str};

const MRLIR: &str = "musicResponsiveListItemRenderer";

/// A page of playlist tracks after the first one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct PlaylistPage {
    pub tracks: Vec<Track>,
    pub continuation: Option<String>,
}

fn thumb_of(renderer: Option<&Value>) -> Option<Thumb> {
    best_thumb(arr(renderer.and_then(|r| {
        nav!(r, "musicThumbnailRenderer", "thumbnail", "thumbnails")
    })))
}

fn tracks_of(items: &[Value]) -> Vec<Track> {
    let mut skipped = 0usize;
    let tracks: Vec<Track> = items
        .iter()
        .filter_map(|i| i.get(MRLIR))
        .filter_map(|i| match parse_list_item(i, false) {
            Some(ShelfItem::Track(t)) => Some(t),
            _ => {
                skipped += 1;
                None
            }
        })
        .collect();
    if skipped > 0 {
        // Unavailable (deleted/private) entries have no watch endpoint.
        tracing::debug!(skipped, "list items without a playable track");
    }
    tracks
}

/// Continuation token of a list, in the new (`continuationItemRenderer`) or
/// old (`continuations[].nextContinuationData`) layout.
fn list_continuation(items: &[Value], shelf: Option<&Value>) -> Option<String> {
    items
        .iter()
        .find_map(|i| {
            nav_str!(
                i,
                "continuationItemRenderer",
                "continuationEndpoint",
                "continuationCommand",
                "token"
            )
        })
        .or_else(|| {
            shelf.and_then(|s| {
                nav_str!(
                    s,
                    "continuations",
                    0,
                    "nextContinuationData",
                    "continuation"
                )
            })
        })
        .map(str::to_owned)
}

fn watch_seed(endpoint: Option<&Value>) -> Option<WatchSeed> {
    let endpoint = endpoint?;
    let w = endpoint
        .get("watchEndpoint")
        .or_else(|| endpoint.get("watchPlaylistEndpoint"))?;
    let s = |k: &str| w.get(k).and_then(Value::as_str).map(str::to_owned);
    Some(WatchSeed {
        video_id: s("videoId"),
        playlist_id: s("playlistId"),
        params: s("params"),
    })
}

fn button_seed(button: Option<&Value>) -> Option<WatchSeed> {
    watch_seed(button.and_then(|b| nav!(b, "buttonRenderer", "navigationEndpoint")))
}

fn header_link(shelf: &Value) -> Option<BrowseLink> {
    let browse = nav!(
        shelf,
        "header",
        "musicCarouselShelfBasicHeaderRenderer",
        "title",
        "runs",
        0,
        "navigationEndpoint",
        "browseEndpoint"
    )?;
    Some(BrowseLink {
        browse_id: browse.get("browseId")?.as_str()?.to_owned(),
        params: browse
            .get("params")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

/// Parses an artist page. Carousels are classified by the type of their items,
/// never by their localized titles: the first album carousel holds albums and a
/// later one (or one whose items are singles/EPs) holds singles.
/// Home shelves (`FEmusic_home`): generic by country without a session.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct HomePage {
    pub shelves: Vec<HomeShelf>,
    /// Token for more shelves.
    pub continuation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct HomeShelf {
    pub title: String,
    /// Small line above the title ("HITS OF EVERY DECADE").
    pub strapline: Option<String>,
    pub items: Vec<ShelfItem>,
}

fn carousel(shelf: &Value) -> Option<HomeShelf> {
    let header = nav!(shelf, "header", "musicCarouselShelfBasicHeaderRenderer");
    let title = runs_text(header.and_then(|h| h.get("title")))?;
    let items: Vec<ShelfItem> = arr(shelf.get("contents"))
        .iter()
        .filter_map(|i| {
            i.get("musicTwoRowItemRenderer")
                .and_then(parse_two_row)
                .or_else(|| i.get(MRLIR).and_then(|r| parse_list_item(r, false)))
        })
        .collect();
    (!items.is_empty()).then(|| HomeShelf {
        title,
        strapline: runs_text(header.and_then(|h| h.get("strapline"))),
        items,
    })
}

fn home_from(list: Option<&Value>) -> HomePage {
    HomePage {
        shelves: arr(list.and_then(|l| l.get("contents")))
            .iter()
            .filter_map(|s| s.get("musicCarouselShelfRenderer"))
            .filter_map(carousel)
            .collect(),
        continuation: list
            .and_then(|l| {
                nav_str!(
                    l,
                    "continuations",
                    0,
                    "nextContinuationData",
                    "continuation"
                )
            })
            .map(str::to_owned),
    }
}

pub fn parse_home(json: &Value) -> HomePage {
    home_from(find_key(json, "sectionListRenderer"))
}

/// A genre or mood button on the explore page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MoodCategory {
    pub title: String,
    /// `params` for [`crate::Ytm::get_mood_playlists`].
    pub params: String,
    /// Stripe color as `#rrggbb`.
    pub color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MoodSection {
    pub title: String,
    pub categories: Vec<MoodCategory>,
}

/// "Moods and genres": grids of category buttons.
pub fn parse_mood_categories(json: &Value) -> Vec<MoodSection> {
    let Some(list) = find_key(json, "sectionListRenderer") else {
        return Vec::new();
    };
    arr(list.get("contents"))
        .iter()
        .filter_map(|s| s.get("gridRenderer"))
        .filter_map(|grid| {
            let title = runs_text(nav!(grid, "header", "gridHeaderRenderer", "title"))?;
            let categories: Vec<MoodCategory> = arr(grid.get("items"))
                .iter()
                .filter_map(|i| i.get("musicNavigationButtonRenderer"))
                .filter_map(|b| {
                    Some(MoodCategory {
                        title: runs_text(b.get("buttonText"))?,
                        params: nav_str!(b, "clickCommand", "browseEndpoint", "params")?.to_owned(),
                        color: nav!(b, "solid", "leftStripeColor")
                            .and_then(Value::as_u64)
                            .map(|argb| format!("#{:06x}", argb & 0xff_ffff)),
                    })
                })
                .collect();
            (!categories.is_empty()).then_some(MoodSection { title, categories })
        })
        .collect()
}

/// The library's playlist grid (`FEmusic_liked_playlists`), without "Liked
/// music" (`LM`, imported as likes) and the "New playlist" button.
pub fn parse_library_playlists(json: &Value) -> Vec<sonora_common::PlaylistSummary> {
    let Some(grid) = find_key(json, "gridRenderer") else {
        return Vec::new();
    };
    arr(grid.get("items"))
        .iter()
        .filter_map(|i| i.get("musicTwoRowItemRenderer"))
        .filter_map(parse_two_row)
        .filter_map(|item| match item {
            ShelfItem::Playlist(p) if p.id != "LM" && !p.id.is_empty() => Some(p),
            _ => None,
        })
        .collect()
}

/// Artists the user subscribes to (`FEmusic_library_corpus_artists`). Library
/// artist pages (`MPLA` + channel id) become plain channel ids.
pub fn parse_library_artists(json: &Value) -> Vec<sonora_common::ArtistSummary> {
    let Some(shelf) = find_key(json, "musicShelfRenderer") else {
        return Vec::new();
    };
    arr(shelf.get("contents"))
        .iter()
        .filter_map(|i| i.get("musicResponsiveListItemRenderer"))
        .filter_map(|i| crate::parse::items::parse_list_item(i, false))
        .filter_map(|item| match item {
            ShelfItem::Artist(mut a) => {
                if let Some(id) = a.id.strip_prefix("MPLA") {
                    a.id = id.to_owned();
                }
                a.id.starts_with("UC").then_some(a)
            }
            _ => None,
        })
        .collect()
}

pub fn parse_home_continuation(json: &Value) -> HomePage {
    home_from(nav!(
        json,
        "continuationContents",
        "sectionListContinuation"
    ))
}

pub fn parse_artist(json: &Value, id: &str) -> Artist {
    let header = nav!(json, "header", "musicImmersiveHeaderRenderer")
        .or_else(|| nav!(json, "header", "musicVisualHeaderRenderer"))
        .or_else(|| find_key(json, "musicImmersiveHeaderRenderer"));
    let h = |k: &str| header.and_then(|h| h.get(k));
    let sub_button = h("subscriptionButton").and_then(|b| b.get("subscribeButtonRenderer"));
    let mut artist = Artist {
        id: id.to_owned(),
        name: runs_text(h("title")).unwrap_or_default(),
        description: runs_text(h("description")),
        subscribers: sub_button.and_then(|b| {
            runs_text(b.get("longSubscriberCountText"))
                .or_else(|| runs_text(b.get("subscriberCountText")))
        }),
        thumbnail: thumb_of(h("thumbnail")),
        top_tracks: Vec::new(),
        albums: Vec::new(),
        singles: Vec::new(),
        videos: Vec::new(),
        playlists: Vec::new(),
        related: Vec::new(),
        albums_link: None,
        singles_link: None,
        songs_playlist_id: None,
        radio: button_seed(h("startRadioButton")),
        shuffle: button_seed(h("playButton")),
    };
    let owner = ArtistRef {
        id: Some(id.to_owned()),
        name: artist.name.clone(),
    };

    let sections = arr(nav!(
        json,
        "contents",
        "singleColumnBrowseResultsRenderer",
        "tabs",
        0,
        "tabRenderer",
        "content",
        "sectionListRenderer",
        "contents"
    ));
    for section in sections {
        if let Some(shelf) = section.get("musicShelfRenderer") {
            artist.top_tracks = tracks_of(arr(shelf.get("contents")));
            for t in &mut artist.top_tracks {
                if t.artists.is_empty() {
                    t.artists.push(owner.clone());
                }
            }
            artist.songs_playlist_id = nav_str!(
                shelf,
                "title",
                "runs",
                0,
                "navigationEndpoint",
                "browseEndpoint",
                "browseId"
            )
            .or_else(|| nav_str!(shelf, "bottomEndpoint", "browseEndpoint", "browseId"))
            .map(|id| id.strip_prefix("VL").unwrap_or(id).to_owned());
        } else if let Some(shelf) = section.get("musicCarouselShelfRenderer") {
            let items: Vec<ShelfItem> = arr(shelf.get("contents"))
                .iter()
                .filter_map(|i| i.get("musicTwoRowItemRenderer"))
                .filter_map(parse_two_row)
                .collect();
            classify_carousel(&mut artist, items, header_link(shelf));
        } else if artist.description.is_none()
            && let Some(desc) = section.get("musicDescriptionShelfRenderer")
        {
            artist.description = runs_text(desc.get("description"));
        }
    }
    artist
}

fn classify_carousel(artist: &mut Artist, items: Vec<ShelfItem>, link: Option<BrowseLink>) {
    let Some(first) = items.first() else {
        return;
    };
    match first {
        ShelfItem::Album(_) => {
            let albums: Vec<AlbumSummary> = items
                .into_iter()
                .filter_map(|i| match i {
                    ShelfItem::Album(a) => Some(a),
                    _ => None,
                })
                .collect();
            let singles_like = albums
                .iter()
                .any(|a| matches!(a.kind, Some(AlbumKind::Single | AlbumKind::Ep)));
            if (singles_like || !artist.albums.is_empty()) && artist.singles.is_empty() {
                artist.singles = albums;
                artist.singles_link = link;
            } else if artist.albums.is_empty() {
                artist.albums = albums;
                artist.albums_link = link;
            }
        }
        ShelfItem::Track(_) => {
            // Only the first video carousel ("Videos"); later ones are live
            // performances and similar.
            if artist.videos.is_empty() {
                artist.videos = items
                    .into_iter()
                    .filter_map(|i| match i {
                        ShelfItem::Track(t) => Some(t),
                        _ => None,
                    })
                    .collect();
            }
        }
        ShelfItem::Artist(_) => artist
            .related
            .extend(items.into_iter().filter_map(|i| match i {
                ShelfItem::Artist(a) => Some(a),
                _ => None,
            })),
        ShelfItem::Playlist(_) => {
            artist
                .playlists
                .extend(items.into_iter().filter_map(|i| match i {
                    ShelfItem::Playlist(p) => Some(p),
                    _ => None,
                }));
        }
    }
}

/// Parses the full discography grid (`get_artist_albums`).
pub fn parse_discography(json: &Value) -> Vec<AlbumSummary> {
    let items = find_key(json, "gridRenderer").map_or(&[][..], |g| arr(g.get("items")));
    items
        .iter()
        .filter_map(|i| i.get("musicTwoRowItemRenderer"))
        .filter_map(parse_two_row)
        .filter_map(|i| match i {
            ShelfItem::Album(a) => Some(a),
            _ => None,
        })
        .collect()
}

fn responsive_header(json: &Value) -> Option<&Value> {
    find_key(json, "musicResponsiveHeaderRenderer")
}

fn header_description(h: &Value) -> Option<String> {
    runs_text(nav!(
        h,
        "description",
        "musicDescriptionShelfRenderer",
        "description"
    ))
}

/// Parses an album page.
pub fn parse_album(json: &Value, id: &str) -> Album {
    let header = responsive_header(json);
    let h = |k: &str| header.and_then(|h| h.get(k));
    let subtitle = arr(h("subtitle").and_then(|s| s.get("runs")));
    let kind = type_label(subtitle).and_then(album_kind);
    let info = parse_runs(subtitle, true);
    let artists = parse_runs(
        arr(h("straplineTextOne").and_then(|s| s.get("runs"))),
        false,
    )
    .artists;
    let title = runs_text(h("title")).unwrap_or_default();
    let thumbnail = thumb_of(h("thumbnail"));
    let shelf = find_key(json, "musicShelfRenderer");
    let mut tracks = tracks_of(arr(shelf.and_then(|s| s.get("contents"))));
    for t in &mut tracks {
        if t.artists.is_empty() {
            t.artists.clone_from(&artists);
        }
        t.album = Some(AlbumRef {
            id: Some(id.to_owned()),
            title: title.clone(),
        });
        if t.thumbnail.is_none() {
            t.thumbnail.clone_from(&thumbnail);
        }
        t.year = t.year.or(info.year);
    }
    let playlist_id = h("buttons")
        .and_then(|b| find_key(b, "watchPlaylistEndpoint"))
        .and_then(|w| w.get("playlistId"))
        .or_else(|| shelf.and_then(|s| find_key(s, "watchEndpoint")?.get("playlistId")))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let duration_ms = tracks
        .iter()
        .map(|t| t.duration_ms)
        .sum::<Option<u64>>()
        .filter(|&d| d > 0);
    Album {
        id: id.to_owned(),
        title,
        kind,
        artists,
        year: info.year,
        description: header.and_then(header_description),
        thumbnail,
        tracks,
        duration_ms,
        playlist_id,
    }
}

fn leading_number(text: &str) -> Option<u32> {
    let digits: String = text
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .filter(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// Track count from "117 K visualizaciones • 59 pistas • 79+ horas" or
/// "166 canciones • 7+ horas": it is always the second-to-last data run.
fn track_total(h: &Value) -> Option<u32> {
    let data: Vec<&str> = arr(nav!(h, "secondSubtitle", "runs"))
        .iter()
        .step_by(2)
        .filter_map(|r| r.get("text")?.as_str())
        .collect();
    let pick = match data.len() {
        0 => return None,
        1 => data[0],
        n => data[n - 2],
    };
    leading_number(pick)
}

fn playlist_author(h: &Value) -> Option<ArtistRef> {
    if let Some(stack) = nav!(h, "facepile", "avatarStackViewModel") {
        let name = nav_str!(stack, "text", "content")?;
        let id = nav_str!(
            stack,
            "rendererContext",
            "commandContext",
            "onTap",
            "innertubeCommand",
            "browseEndpoint",
            "browseId"
        );
        return Some(ArtistRef {
            id: id.map(str::to_owned),
            name: name.to_owned(),
        });
    }
    parse_runs(arr(nav!(h, "straplineTextOne", "runs")), false)
        .artists
        .into_iter()
        .next()
}

/// Parses the first page of a playlist.
pub fn parse_playlist(json: &Value, id: &str) -> Playlist {
    let header = responsive_header(json);
    let shelf = find_key(json, "musicPlaylistShelfRenderer");
    let items = arr(shelf.and_then(|s| s.get("contents")));
    Playlist {
        id: id.strip_prefix("VL").unwrap_or(id).to_owned(),
        title: header
            .and_then(|h| runs_text(h.get("title")))
            .unwrap_or_default(),
        author: header.and_then(playlist_author),
        description: header.and_then(header_description),
        thumbnail: thumb_of(header.and_then(|h| h.get("thumbnail"))),
        tracks: tracks_of(items),
        total: header.and_then(track_total),
        continuation: list_continuation(items, shelf),
    }
}

/// Parses a playlist continuation page (new and old layouts).
pub fn parse_playlist_continuation(json: &Value) -> PlaylistPage {
    if let Some(shelf) = nav!(
        json,
        "continuationContents",
        "musicPlaylistShelfContinuation"
    ) {
        let items = arr(shelf.get("contents"));
        return PlaylistPage {
            tracks: tracks_of(items),
            continuation: list_continuation(items, Some(shelf)),
        };
    }
    let mut page = PlaylistPage::default();
    for action in arr(json.get("onResponseReceivedActions")) {
        let items = arr(nav!(
            action,
            "appendContinuationItemsAction",
            "continuationItems"
        ));
        page.tracks.extend(tracks_of(items));
        if page.continuation.is_none() {
            page.continuation = list_continuation(items, None);
        }
    }
    page
}
