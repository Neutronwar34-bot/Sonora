use serde::{Deserialize, Serialize};
use sonora_common::settings::Settings;
use specta::Type;

/// Emitted after settings change, with the names of the changed sections.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct SettingsChanged {
    pub settings: Settings,
    pub sections: Vec<String>,
}

/// What part of the library changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LibraryScope {
    Likes,
    /// Playlist list or metadata (sidebar).
    Playlists,
    /// Items of `playlist_id`.
    PlaylistItems,
    Albums,
    Artists,
    /// Downloaded files (badges, "downloaded only" filters).
    Downloads,
    /// Generated playlists (mixes, discovery, radar) and new releases.
    Mixes,
    /// Imported local files.
    Local,
}

/// Emitted after every library write so every view refreshes instantly.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct LibraryChanged {
    pub scope: LibraryScope,
    pub playlist_id: Option<String>,
}

/// A release notification was shown: the app opens the album when the
/// user comes back to it right after (tapping the notification).
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ReleaseAnnounced {
    pub album_id: String,
    pub title: String,
    pub artist: String,
}

/// Bytes downloaded so far for one job.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct DownloadProgress {
    pub id: i64,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
}

/// Progress of running downloads, batched every 500 ms.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct DownloadsProgress {
    pub items: Vec<DownloadProgress>,
}

/// A download changed state (queued, started, finished, failed, removed).
/// `finished` carries the track id when a file was just completed.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct DownloadsChanged {
    pub finished: Option<String>,
}
