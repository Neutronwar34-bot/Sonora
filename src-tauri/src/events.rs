use serde::{Deserialize, Serialize};
use sonora_common::settings::Settings;
use specta::Type;

/// Emitted after settings change, with the names of the changed sections.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct SettingsChanged {
    pub settings: Settings,
    pub sections: Vec<String>,
}
