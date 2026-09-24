use crate::error::AppResult;

/// Called by the UI after the shell's first paint. Shows the main window,
/// which is created hidden to avoid a white flash on startup.
#[tauri::command]
#[specta::specta]
pub fn app_ready(window: tauri::WebviewWindow) -> AppResult<()> {
    if let Some(elapsed) = crate::perf::mark_app_ready() {
        tracing::info!(startup_ms = elapsed.as_millis() as u64, "app_ready");
    }
    window.show()?;
    window.set_focus()?;
    Ok(())
}
