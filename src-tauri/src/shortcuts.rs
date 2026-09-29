//! Optional system-wide shortcuts (off by default; media keys always work
//! through the OS media session). In-app shortcuts live in the UI.

// Global shortcuts don't exist on phones: only the no-op `apply` is used there.
#![cfg_attr(mobile, allow(unused_imports, dead_code))]

use std::sync::Arc;

use sonora_common::settings::ShortcutSettings;
use tauri::{AppHandle, Manager};
#[cfg(desktop)]
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::player::Player;

/// Global actions and their default accelerators. Overrides use the ids
/// `global.<action>` in `ShortcutSettings::overrides`.
pub const GLOBALS: [(&str, &str); 3] = [
    ("toggle", "CommandOrControl+Alt+Space"),
    ("next", "CommandOrControl+Alt+Right"),
    ("previous", "CommandOrControl+Alt+Left"),
];

/// Re-registers global shortcuts from settings.
#[cfg(mobile)]
pub fn apply(_app: &AppHandle, _settings: &ShortcutSettings) {}

#[cfg(desktop)]
pub fn apply(app: &AppHandle, settings: &ShortcutSettings) {
    let gs = app.global_shortcut();
    if let Err(e) = gs.unregister_all() {
        tracing::debug!("cannot unregister global shortcuts: {e}");
    }
    if !settings.global_enabled {
        return;
    }
    for (action, default) in GLOBALS {
        let accel = settings
            .overrides
            .get(&format!("global.{action}"))
            .map_or(default, String::as_str);
        if accel.trim().is_empty() {
            continue;
        }
        let result = gs.on_shortcut(accel, move |app, _shortcut, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            let Some(player) = app.try_state::<Arc<Player>>() else {
                return;
            };
            let player = player.inner().clone();
            match action {
                "toggle" => player.toggle(),
                "next" => player.next(),
                _ => player.previous(),
            }
        });
        if let Err(e) = result {
            // Another app may own the combination: keep going with the rest.
            tracing::warn!(accel, "cannot register global shortcut: {e}");
        }
    }
}
