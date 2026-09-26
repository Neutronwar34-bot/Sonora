//! Watch playlists (`next` endpoint): "up next", radio and the ids of the
//! lyrics and related tabs.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sonora_common::{Track, TrackKind};
use specta::Type;

use crate::nav::{arr, find_key, runs_text};
use crate::parse::items::best_thumb;
use crate::parse::runs::{parse_duration, parse_runs};
use crate::{nav, nav_str};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct WatchPlaylist {
    pub tracks: Vec<Track>,
    pub playlist_id: Option<String>,
    /// Token for more radio tracks (radios are endless).
    pub continuation: Option<String>,
    /// `browseId` of the lyrics tab, when the track has lyrics.
    pub lyrics_id: Option<String>,
    /// `browseId` of the "related" tab.
    pub related_id: Option<String>,
}

/// Lyrics from the lyrics tab (plain text; YouTube Music rarely syncs them here).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct YtLyrics {
    pub text: String,
    /// Provider credit, e.g. "Source: LyricFind".
    pub source: Option<String>,
}

/// Parses the `browse` response of a lyrics tab.
pub fn parse_lyrics(json: &Value) -> Option<YtLyrics> {
    let shelf = find_key(json, "musicDescriptionShelfRenderer")?;
    let text = runs_text(shelf.get("description"))?.replace("\r\n", "\n");
    if text.trim().is_empty() {
        return None;
    }
    Some(YtLyrics {
        text,
        source: runs_text(shelf.get("footer")),
    })
}

fn panel_video(v: &Value) -> Option<Track> {
    let watch = nav!(v, "navigationEndpoint", "watchEndpoint");
    let video_id = v
        .get("videoId")
        .or_else(|| watch?.get("videoId"))?
        .as_str()?;
    let info = parse_runs(arr(nav!(v, "longBylineText", "runs")), false);
    let vt = watch.and_then(|w| {
        nav_str!(
            w,
            "watchEndpointMusicSupportedConfigs",
            "watchEndpointMusicConfig",
            "musicVideoType"
        )
    });
    Some(Track {
        video_id: video_id.to_owned(),
        title: runs_text(v.get("title"))?,
        artists: info.artists,
        album: info.album,
        duration_ms: runs_text(v.get("lengthText"))
            .and_then(|t| parse_duration(&t))
            .or(info.duration_ms),
        thumbnail: best_thumb(arr(nav!(v, "thumbnail", "thumbnails"))),
        explicit: arr(v.get("badges")).iter().any(|b| {
            nav_str!(b, "musicInlineBadgeRenderer", "icon", "iconType")
                == Some("MUSIC_EXPLICIT_BADGE")
        }),
        kind: vt.map_or(TrackKind::Video, TrackKind::from_music_video_type),
        year: info.year,
    })
}

fn tab_browse_id<'v>(tabs: &'v [Value], page_type: &str) -> Option<&'v str> {
    tabs.iter().find_map(|t| {
        let browse = nav!(t, "tabRenderer", "endpoint", "browseEndpoint")?;
        let pt = nav_str!(
            browse,
            "browseEndpointContextSupportedConfigs",
            "browseEndpointContextMusicConfig",
            "pageType"
        )?;
        (pt == page_type)
            .then(|| browse.get("browseId")?.as_str())
            .flatten()
    })
}

fn parse_panel(panel: &Value, out: &mut WatchPlaylist) {
    for entry in arr(panel.get("contents")) {
        let video = entry.get("playlistPanelVideoRenderer").or_else(|| {
            nav!(
                entry,
                "playlistPanelVideoWrapperRenderer",
                "primaryRenderer",
                "playlistPanelVideoRenderer"
            )
        });
        if let Some(t) = video.and_then(panel_video) {
            out.tracks.push(t);
        }
    }
    out.continuation = nav_str!(
        panel,
        "continuations",
        0,
        "nextRadioContinuationData",
        "continuation"
    )
    .or_else(|| {
        nav_str!(
            panel,
            "continuations",
            0,
            "nextContinuationData",
            "continuation"
        )
    })
    .map(str::to_owned);
    if out.playlist_id.is_none() {
        out.playlist_id = panel
            .get("playlistId")
            .and_then(Value::as_str)
            .map(str::to_owned);
    }
}

/// Parses a `next` response (first page).
pub fn parse_watch(json: &Value) -> WatchPlaylist {
    let mut out = WatchPlaylist::default();
    let tabs = arr(nav!(
        json,
        "contents",
        "singleColumnMusicWatchNextResultsRenderer",
        "tabbedRenderer",
        "watchNextTabbedResultsRenderer",
        "tabs"
    ));
    if let Some(panel) = find_key(json, "playlistPanelRenderer") {
        parse_panel(panel, &mut out);
    }
    out.lyrics_id = tab_browse_id(tabs, "MUSIC_PAGE_TYPE_TRACK_LYRICS").map(str::to_owned);
    out.related_id = tab_browse_id(tabs, "MUSIC_PAGE_TYPE_TRACK_RELATED").map(str::to_owned);
    out
}

/// Parses a `next` continuation (more radio tracks).
pub fn parse_watch_continuation(json: &Value) -> WatchPlaylist {
    let mut out = WatchPlaylist::default();
    if let Some(panel) = nav!(json, "continuationContents", "playlistPanelContinuation") {
        parse_panel(panel, &mut out);
    }
    out
}
