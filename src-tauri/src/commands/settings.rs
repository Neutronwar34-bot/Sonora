use sonora_common::settings::{Settings, SettingsPatch};
use tauri::{AppHandle, State};
use tauri_specta::Event;

use crate::error::{AppError, AppResult};
use crate::events::SettingsChanged;
use crate::state::AppState;

fn lock_err<T>(_: T) -> AppError {
    AppError::internal("settings lock poisoned")
}

#[tauri::command]
#[specta::specta]
pub fn settings_get(state: State<'_, AppState>) -> AppResult<Settings> {
    Ok(state.settings.lock().map_err(lock_err)?.clone())
}

/// Applies a patch (whole sections) and returns the resulting settings.
#[tauri::command]
#[specta::specta]
pub fn settings_set(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: SettingsPatch,
) -> AppResult<Settings> {
    let (settings, changed) = {
        let mut current = state.settings.lock().map_err(lock_err)?;
        let changed = current.apply(patch);
        (current.clone(), changed)
    };
    if !changed.is_empty() {
        let sections = changed.into_iter().map(String::from).collect();
        SettingsChanged {
            settings: settings.clone(),
            sections,
        }
        .emit(&app)?;
    }
    Ok(settings)
}
