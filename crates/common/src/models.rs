//! Domain models shared by the catalog client, library and UI (see `docs/specs/yt-client.md`).

use serde::{Deserialize, Serialize};
use specta::Type;

/// A thumbnail. `url` is the base URL; sizes are requested later with suffixes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Thumb {
    pub url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Where a track comes from. Derived from `musicVideoType` for YouTube Music items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    /// Official audio track (`MUSIC_VIDEO_TYPE_ATV`).
    Song,
    /// Official music video (`OMV`) or user upload (`UGC`).
    Video,
    /// File imported from the user's disk.
    Local,
}

impl TrackKind {
    /// Maps an Innertube `musicVideoType` value. Unknown types are treated as videos.
    pub fn from_music_video_type(value: &str) -> Self {
        match value {
            "MUSIC_VIDEO_TYPE_ATV" => Self::Song,
            _ => Self::Video,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Song => "song",
            Self::Video => "video",
            Self::Local => "local",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ArtistRef {
    pub id: Option<String>,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AlbumRef {
    pub id: Option<String>,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Track {
    pub video_id: String,
    pub title: String,
    pub artists: Vec<ArtistRef>,
    pub album: Option<AlbumRef>,
    pub duration_ms: Option<u64>,
    pub thumbnail: Option<Thumb>,
    pub explicit: bool,
    pub kind: TrackKind,
    pub year: Option<u16>,
}

impl Track {
    /// Artist names joined as "A, B", the denormalized form stored in the library.
    pub fn artist_names(&self) -> String {
        self.artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum AlbumKind {
    Album,
    Ep,
    Single,
}

/// Album as shown in grids and shelves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AlbumSummary {
    pub id: String,
    pub title: String,
    pub artists: Vec<ArtistRef>,
    pub year: Option<u16>,
    pub kind: Option<AlbumKind>,
    pub thumbnail: Option<Thumb>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Album {
    pub id: String,
    pub title: String,
    pub kind: Option<AlbumKind>,
    pub artists: Vec<ArtistRef>,
    pub year: Option<u16>,
    pub description: Option<String>,
    pub thumbnail: Option<Thumb>,
    pub tracks: Vec<Track>,
    pub duration_ms: Option<u64>,
    /// `audioPlaylistId`, used to play or download the whole album.
    pub playlist_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ArtistSummary {
    pub id: String,
    pub name: String,
    pub subscribers: Option<String>,
    pub thumbnail: Option<Thumb>,
}

/// Link to another catalog page, e.g. an artist's full discography.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct BrowseLink {
    pub browse_id: String,
    pub params: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub subscribers: Option<String>,
    pub thumbnail: Option<Thumb>,
    pub top_tracks: Vec<Track>,
    pub albums: Vec<AlbumSummary>,
    pub singles: Vec<AlbumSummary>,
    pub videos: Vec<Track>,
    pub playlists: Vec<PlaylistSummary>,
    pub related: Vec<ArtistSummary>,
    /// Full album / singles lists, when the page shows only part of them.
    pub albums_link: Option<BrowseLink>,
    pub singles_link: Option<BrowseLink>,
    /// Playlist with all the artist's songs (without the `VL` prefix).
    pub songs_playlist_id: Option<String>,
    /// Seeds of the artist radio ("Mix") and of the shuffled songs.
    pub radio: Option<WatchSeed>,
    pub shuffle: Option<WatchSeed>,
}

/// Where a radio or watch playlist starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct WatchSeed {
    pub video_id: Option<String>,
    pub playlist_id: Option<String>,
    pub params: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PlaylistSummary {
    pub id: String,
    pub title: String,
    pub author: Option<String>,
    pub track_count: Option<u32>,
    pub thumbnail: Option<Thumb>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Playlist {
    pub id: String,
    pub title: String,
    pub author: Option<ArtistRef>,
    pub description: Option<String>,
    pub thumbnail: Option<Thumb>,
    pub tracks: Vec<Track>,
    pub total: Option<u32>,
    /// Token to fetch the next page, if any.
    pub continuation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", content = "item", rename_all = "lowercase")]
pub enum ShelfItem {
    Track(Track),
    Album(AlbumSummary),
    Artist(ArtistSummary),
    Playlist(PlaylistSummary),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Shelf {
    pub title: String,
    pub items: Vec<ShelfItem>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Track {
        Track {
            video_id: "abc".into(),
            title: "Song".into(),
            artists: vec![
                ArtistRef {
                    id: Some("UC1".into()),
                    name: "A".into(),
                },
                ArtistRef {
                    id: None,
                    name: "B".into(),
                },
            ],
            album: None,
            duration_ms: Some(225_000),
            thumbnail: None,
            explicit: false,
            kind: TrackKind::Song,
            year: None,
        }
    }

    #[test]
    fn artist_names_are_joined() {
        assert_eq!(track().artist_names(), "A, B");
    }

    #[test]
    fn music_video_type_maps_to_kind() {
        assert_eq!(
            TrackKind::from_music_video_type("MUSIC_VIDEO_TYPE_ATV"),
            TrackKind::Song
        );
        assert_eq!(
            TrackKind::from_music_video_type("MUSIC_VIDEO_TYPE_OMV"),
            TrackKind::Video
        );
        assert_eq!(
            TrackKind::from_music_video_type("MUSIC_VIDEO_TYPE_UGC"),
            TrackKind::Video
        );
    }

    #[test]
    fn shelf_item_roundtrips_through_json() {
        let item = ShelfItem::Track(track());
        let json = serde_json::to_string(&item).unwrap();
        assert!(json.starts_with(r#"{"type":"track""#));
        let back: ShelfItem = serde_json::from_str(&json).unwrap();
        assert_eq!(back, item);
    }
}
