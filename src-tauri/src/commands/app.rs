use crate::error::AppResult;

/// Called by the UI after the shell's first paint. Shows the main window,
/// which is created hidden to avoid a white flash on startup.
#[tauri::command]
#[specta::specta]
pub fn app_ready(window: tauri::WebviewWindow) -> AppResult<()> {
    window.show()?;
    window.set_focus()?;
    Ok(())
}
