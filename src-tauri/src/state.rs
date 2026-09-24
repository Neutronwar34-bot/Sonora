use std::sync::Mutex;

use sonora_common::settings::Settings;

/// Global app state managed by Tauri.
#[derive(Default)]
pub struct AppState {
    pub settings: Mutex<Settings>,
}
