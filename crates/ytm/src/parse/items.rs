//! List items (`musicResponsiveListItemRenderer`) and the top-result card
//! (`musicCardShelfRenderer`). The item type is decided from browse page
//! types, browse id prefixes and `musicVideoType`, which don't depend on the
//! interface language.

use serde_json::Value;
use sonora_common::{
    AlbumKind, AlbumSummary, ArtistSummary, PlaylistSummary, ShelfItem, Thumb, Track, TrackKind,
};

use super::runs::{RunInfo, parse_duration, parse_runs, type_label};
use crate::nav::{arr, runs_text};
use crate::{nav, nav_str};

/// Picks the largest thumbnail.
pub fn best_thumb(thumbs: &[Value]) -> Option<Thumb> {
    thumbs
        .iter()
        .filter_map(|t| {
            Some(Thumb {
                url: t.get("url")?.as_str()?.to_owned(),
                width: t.get("width").and_then(Value::as_u64).map(|w| w as u32),
                height: t.get("height").and_then(Value::as_u64).map(|h| h as u32),
            })
        })
        .max_by_key(|t| t.width.unwrap_or(0))
}

fn item_thumb(item: &Value) -> Option<Thumb> {
    best_thumb(arr(nav!(
        item,
        "thumbnail",
        "musicThumbnailRenderer",
        "thumbnail",
        "thumbnails"
    )))
}

fn flex_runs(item: &Value, col: usize) -> &[Value] {
    arr(nav!(
        item,
        "flexColumns",
        col,
        "musicResponsiveListItemFlexColumnRenderer",
        "text",
        "runs"
    ))
}

fn flex_text(item: &Value, col: usize) -> Option<String> {
    runs_text(nav!(
        item,
        "flexColumns",
        col,
        "musicResponsiveListItemFlexColumnRenderer",
        "text"
    ))
}

/// Maps a localized album type label to a kind. Unknown labels yield `None`.
pub fn album_kind(label: &str) -> Option<AlbumKind> {
    match label.trim().to_lowercase().as_str() {
        "álbum" | "album" | "albumi" | "albüm" => Some(AlbumKind::Album),
        "ep" => Some(AlbumKind::Ep),
        "sencillo" | "single" | "singolo" | "simple" => Some(AlbumKind::Single),
        _ => None,
    }
}

fn is_explicit(item: &Value) -> bool {
    arr(item.get("badges")).iter().any(|b| {
        nav_str!(b, "musicInlineBadgeRenderer", "icon", "iconType") == Some("MUSIC_EXPLICIT_BADGE")
    })
}

/// `watchEndpoint` of the item, wherever this layout put it.
fn watch_endpoint(item: &Value) -> Option<&Value> {
    nav!(
        item,
        "overlay",
        "musicItemThumbnailOverlayRenderer",
        "content",
        "musicPlayButtonRenderer",
        "playNavigationEndpoint",
        "watchEndpoint"
    )
    .or_else(|| nav!(item, "navigationEndpoint", "watchEndpoint"))
    .or_else(|| {
        nav!(
            item,
            "flexColumns",
            0,
            "musicResponsiveListItemFlexColumnRenderer",
            "text",
            "runs",
            0,
            "navigationEndpoint",
            "watchEndpoint"
        )
    })
}

fn video_type(watch: &Value) -> Option<&str> {
    nav_str!(
        watch,
        "watchEndpointMusicSupportedConfigs",
        "watchEndpointMusicConfig",
        "musicVideoType"
    )
}

fn browse_page(item: &Value) -> Option<(&str, Option<&str>)> {
    let browse = nav!(item, "navigationEndpoint", "browseEndpoint")?;
    let id = browse.get("browseId")?.as_str()?;
    let page = nav_str!(
        browse,
        "browseEndpointContextSupportedConfigs",
        "browseEndpointContextMusicConfig",
        "pageType"
    );
    Some((id, page))
}

/// Parses `3:45` from the fixed column some layouts use for durations.
fn fixed_duration(item: &Value) -> Option<u64> {
    let text = runs_text(nav!(
        item,
        "fixedColumns",
        0,
        "musicResponsiveListItemFixedColumnRenderer",
        "text"
    ))?;
    parse_duration(&text)
}

fn parse_track(item: &Value, watch: &Value, has_type_prefix: bool) -> Option<Track> {
    let video_id = watch
        .get("videoId")
        .and_then(Value::as_str)
        .or_else(|| nav_str!(item, "playlistItemData", "videoId"))?;
    let title = flex_text(item, 0)?;
    let mut runs = flex_runs(item, 1).to_vec();
    if !flex_runs(item, 2).is_empty() {
        runs.push(serde_json::json!({"text": " • "}));
        runs.extend_from_slice(flex_runs(item, 2));
    }
    let info: RunInfo = parse_runs(&runs, has_type_prefix);
    // Podcast episodes are not music; skip them.
    let vt = video_type(watch);
    if vt == Some("MUSIC_VIDEO_TYPE_PODCAST_EPISODE") {
        return None;
    }
    Some(Track {
        video_id: video_id.to_owned(),
        title,
        artists: info.artists,
        album: info.album,
        duration_ms: info.duration_ms.or_else(|| fixed_duration(item)),
        thumbnail: item_thumb(item),
        explicit: is_explicit(item),
        kind: vt.map_or(TrackKind::Video, TrackKind::from_music_video_type),
        year: info.year,
    })
}

fn parse_album(item: &Value, id: &str, has_type_prefix: bool) -> Option<ShelfItem> {
    let runs = flex_runs(item, 1);
    let kind = type_label(runs).and_then(album_kind);
    // Album subtitles always start with the type label ("Álbum • Artista • 2022").
    let info = parse_runs(runs, has_type_prefix || kind.is_some());
    Some(ShelfItem::Album(AlbumSummary {
        id: id.to_owned(),
        title: flex_text(item, 0)?,
        artists: info.artists,
        year: info.year,
        kind,
        thumbnail: item_thumb(item),
    }))
}

fn parse_artist(item: &Value, id: &str) -> Option<ShelfItem> {
    // "Artista • 42,3 M de suscriptores": the last data run is the count.
    let subscribers = trailing_count(flex_runs(item, 1));
    Some(ShelfItem::Artist(ArtistSummary {
        id: id.to_owned(),
        name: flex_text(item, 0)?,
        subscribers,
        thumbnail: item_thumb(item),
    }))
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

fn parse_playlist(item: &Value, browse_id: &str, has_type_prefix: bool) -> Option<ShelfItem> {
    playlist_from_runs(
        browse_id,
        flex_text(item, 0)?,
        flex_runs(item, 1),
        has_type_prefix,
        item_thumb(item),
    )
}

fn playlist_from_runs(
    browse_id: &str,
    title: String,
    runs: &[Value],
    has_type_prefix: bool,
    thumbnail: Option<Thumb>,
) -> Option<ShelfItem> {
    let id = browse_id.strip_prefix("VL").unwrap_or(browse_id);
    let data: Vec<&Value> = runs
        .iter()
        .step_by(2)
        .skip(usize::from(has_type_prefix && runs.len() > 2))
        .collect();
    // Author is the first remaining run (linked or not); a trailing numeric run is the count.
    let author = data
        .first()
        .and_then(|r| r.get("text")?.as_str())
        .filter(|t| !t.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .map(str::to_owned);
    let track_count = data
        .iter()
        .rev()
        .filter_map(|r| r.get("text")?.as_str())
        .find(|t| t.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .and_then(leading_number);
    Some(ShelfItem::Playlist(PlaylistSummary {
        id: id.to_owned(),
        title,
        author,
        track_count,
        thumbnail,
    }))
}

/// Parses one `musicResponsiveListItemRenderer`. `has_type_prefix` is true in
/// unfiltered search, where subtitles start with a type label.
pub fn parse_list_item(item: &Value, has_type_prefix: bool) -> Option<ShelfItem> {
    if let Some((id, page)) = browse_page(item) {
        return match page {
            Some("MUSIC_PAGE_TYPE_ALBUM" | "MUSIC_PAGE_TYPE_AUDIOBOOK") => {
                parse_album(item, id, has_type_prefix)
            }
            Some("MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_LIBRARY_ARTIST") => {
                parse_artist(item, id)
            }
            Some("MUSIC_PAGE_TYPE_PLAYLIST") => parse_playlist(item, id, has_type_prefix),
            // Profiles, podcasts and episodes are out of scope.
            Some(_) => None,
            None if id.starts_with("MPRE") => parse_album(item, id, has_type_prefix),
            None if id.starts_with("UC") => parse_artist(item, id),
            None if id.starts_with("VL") => parse_playlist(item, id, has_type_prefix),
            None => None,
        };
    }
    let watch = watch_endpoint(item)?;
    parse_track(item, watch, has_type_prefix).map(ShelfItem::Track)
}

/// Subscriber / listener count: the last data run, when it starts with a digit.
fn trailing_count(runs: &[Value]) -> Option<String> {
    runs.iter()
        .step_by(2)
        .filter_map(|r| r.get("text")?.as_str())
        .next_back()
        .filter(|t| t.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .map(str::to_owned)
}

/// Parses one `musicTwoRowItemRenderer` (carousels on artist, album and home
/// pages, and the discography grid).
pub fn parse_two_row(item: &Value) -> Option<ShelfItem> {
    let title = runs_text(item.get("title"))?;
    let subtitle = arr(nav!(item, "subtitle", "runs"));
    let thumbnail = best_thumb(arr(nav!(
        item,
        "thumbnailRenderer",
        "musicThumbnailRenderer",
        "thumbnail",
        "thumbnails"
    )));
    if let Some((id, page)) = browse_page(item) {
        let kind = match page {
            Some(p) => p,
            None if id.starts_with("MPRE") => "MUSIC_PAGE_TYPE_ALBUM",
            None if id.starts_with("UC") => "MUSIC_PAGE_TYPE_ARTIST",
            None if id.starts_with("VL") => "MUSIC_PAGE_TYPE_PLAYLIST",
            None => return None,
        };
        return match kind {
            "MUSIC_PAGE_TYPE_ALBUM" | "MUSIC_PAGE_TYPE_AUDIOBOOK" => {
                let album_kind = type_label(subtitle).and_then(album_kind);
                let info = parse_runs(subtitle, album_kind.is_some());
                Some(ShelfItem::Album(AlbumSummary {
                    id: id.to_owned(),
                    title,
                    artists: info.artists,
                    year: info.year,
                    kind: album_kind,
                    thumbnail,
                }))
            }
            "MUSIC_PAGE_TYPE_ARTIST" | "MUSIC_PAGE_TYPE_LIBRARY_ARTIST" => {
                Some(ShelfItem::Artist(ArtistSummary {
                    id: id.to_owned(),
                    name: title,
                    subscribers: trailing_count(subtitle),
                    thumbnail,
                }))
            }
            "MUSIC_PAGE_TYPE_PLAYLIST" => playlist_from_runs(id, title, subtitle, true, thumbnail),
            _ => None,
        };
    }
    let watch = nav!(item, "navigationEndpoint", "watchEndpoint")?;
    let vt = video_type(watch);
    if vt == Some("MUSIC_VIDEO_TYPE_PODCAST_EPISODE") {
        return None;
    }
    let info = parse_runs(subtitle, false);
    Some(ShelfItem::Track(Track {
        video_id: watch.get("videoId")?.as_str()?.to_owned(),
        title,
        artists: info.artists,
        album: info.album,
        duration_ms: info.duration_ms,
        thumbnail,
        explicit: arr(item.get("subtitleBadges")).iter().any(|b| {
            nav_str!(b, "musicInlineBadgeRenderer", "icon", "iconType")
                == Some("MUSIC_EXPLICIT_BADGE")
        }),
        kind: vt.map_or(TrackKind::Video, TrackKind::from_music_video_type),
        year: info.year,
    }))
}

/// Parses the top-result card of an unfiltered search.
pub fn parse_card(card: &Value) -> Option<ShelfItem> {
    let title_run = nav!(card, "title", "runs", 0)?;
    let title = title_run.get("text")?.as_str()?.to_owned();
    let thumbnail = best_thumb(arr(nav!(
        card,
        "thumbnail",
        "musicThumbnailRenderer",
        "thumbnail",
        "thumbnails"
    )));
    let subtitle = arr(nav!(card, "subtitle", "runs"));

    if let Some(browse) = nav!(title_run, "navigationEndpoint", "browseEndpoint") {
        let id = browse.get("browseId")?.as_str()?;
        let page = nav_str!(
            browse,
            "browseEndpointContextSupportedConfigs",
            "browseEndpointContextMusicConfig",
            "pageType"
        );
        return match page {
            Some("MUSIC_PAGE_TYPE_ARTIST") => Some(ShelfItem::Artist(ArtistSummary {
                id: id.to_owned(),
                name: title,
                subscribers: trailing_count(subtitle),
                thumbnail,
            })),
            Some("MUSIC_PAGE_TYPE_ALBUM") => {
                let kind = type_label(subtitle).and_then(album_kind);
                let info = parse_runs(subtitle, true);
                Some(ShelfItem::Album(AlbumSummary {
                    id: id.to_owned(),
                    title,
                    artists: info.artists,
                    year: info.year,
                    kind,
                    thumbnail,
                }))
            }
            Some("MUSIC_PAGE_TYPE_PLAYLIST") => Some(ShelfItem::Playlist(PlaylistSummary {
                id: id.strip_prefix("VL").unwrap_or(id).to_owned(),
                title,
                author: parse_runs(subtitle, true)
                    .artists
                    .first()
                    .map(|a| a.name.clone()),
                track_count: None,
                thumbnail,
            })),
            _ => None,
        };
    }

    let watch = nav!(card, "onTap", "watchEndpoint")
        .or_else(|| nav!(title_run, "navigationEndpoint", "watchEndpoint"))?;
    let vt = video_type(watch);
    if vt == Some("MUSIC_VIDEO_TYPE_PODCAST_EPISODE") {
        return None;
    }
    let info = parse_runs(subtitle, true);
    Some(ShelfItem::Track(Track {
        video_id: watch.get("videoId")?.as_str()?.to_owned(),
        title,
        artists: info.artists,
        album: info.album,
        duration_ms: info.duration_ms,
        thumbnail,
        explicit: is_explicit(card)
            || arr(card.get("subtitleBadges")).iter().any(|b| {
                nav_str!(b, "musicInlineBadgeRenderer", "icon", "iconType")
                    == Some("MUSIC_EXPLICIT_BADGE")
            }),
        kind: vt.map_or(TrackKind::Video, TrackKind::from_music_video_type),
        year: info.year,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_kinds_from_labels() {
        assert_eq!(album_kind("Álbum"), Some(AlbumKind::Album));
        assert_eq!(album_kind("Sencillo"), Some(AlbumKind::Single));
        assert_eq!(album_kind("EP"), Some(AlbumKind::Ep));
        assert_eq!(album_kind("Canción"), None);
    }

    #[test]
    fn leading_numbers() {
        assert_eq!(leading_number("125 canciones"), Some(125));
        assert_eq!(leading_number("1.250 canciones"), Some(1250));
        assert_eq!(leading_number("canciones"), None);
    }
}
