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
}

/// Emitted after every library write so every view refreshes instantly.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct LibraryChanged {
    pub scope: LibraryScope,
    pub playlist_id: Option<String>,
}
