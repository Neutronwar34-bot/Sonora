use sonora_common::settings::{Settings, SettingsPatch};
use tauri::Manager;
use tauri::{AppHandle, State};
use tauri_specta::Event;

use crate::error::{AppError, AppResult};
use crate::events::SettingsChanged;
use crate::state::AppState;

fn lock_err<T>(_: T) -> AppError {
    AppError::internal("settings lock poisoned")
}

/// Returns the persisted settings (waits for the database on first use).
#[tauri::command]
#[specta::specta]
pub async fn settings_get(state: State<'_, AppState>) -> AppResult<Settings> {
    state.db().await?;
    Ok(state.settings.lock().map_err(lock_err)?.clone())
}

/// Applies a patch (whole sections), persists the changed sections and
/// returns the resulting settings.
#[tauri::command]
#[specta::specta]
pub async fn settings_set(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: SettingsPatch,
) -> AppResult<Settings> {
    let db = state.db().await?;
    let (settings, changed, before) = {
        let mut current = state.settings.lock().map_err(lock_err)?;
        let before = current.library.clone();
        let changed = current.apply(patch);
        (current.clone(), changed, before)
    };
    if changed.is_empty() {
        return Ok(settings);
    }
    if changed.contains(&"region") {
        state.apply_locale(&settings);
    }
    if changed.contains(&"storage") {
        state.apply_storage(&settings);
    }
    if (changed.contains(&"playback") || changed.contains(&"equalizer"))
        && let Some(player) = app.try_state::<std::sync::Arc<crate::player::Player>>()
    {
        player.set_output_device(settings.playback.output_device.clone());
        player.apply_audio_settings(&settings);
    }
    if settings.library.local_folders != before.local_folders
        && let Some(local) = app.try_state::<std::sync::Arc<crate::local_files::LocalLibrary>>()
    {
        local.request_scan();
    }
    if changed.contains(&"accounts") {
        crate::discord::apply(&app);
    }
    if changed.contains(&"shortcuts") {
        crate::shortcuts::apply(&app, &settings.shortcuts);
    }
    let to_save = settings.clone();
    let sections = changed.clone();
    db.write(move |conn| sonora_library::settings::save(conn, &to_save, &sections))
        .await?;
    SettingsChanged {
        settings: settings.clone(),
        sections: changed.into_iter().map(String::from).collect(),
    }
    .emit(&app)?;
    // Another library source: every library view reloads.
    if settings.library.source != before.source {
        use crate::events::{LibraryChanged, LibraryScope};
        for scope in [
            LibraryScope::Likes,
            LibraryScope::Playlists,
            LibraryScope::Albums,
            LibraryScope::Artists,
        ] {
            LibraryChanged {
                scope,
                playlist_id: None,
            }
            .emit(&app)?;
        }
    }
    Ok(settings)
}
