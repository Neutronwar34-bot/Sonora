use crate::error::AppResult;

/// Called by the UI after the shell's first paint. Shows the main window,
/// which is created hidden to avoid a white flash on startup.
#[tauri::command]
#[specta::specta]
pub fn app_ready(window: tauri::WebviewWindow) -> AppResult<()> {
    if let Some(elapsed) = crate::perf::mark_app_ready() {
        tracing::info!(startup_ms = elapsed.as_millis() as u64, "app_ready");
    }
    #[cfg(target_os = "android")]
    {
        // Phones have no window to show or focus; set up the JNI bridge instead.
        crate::android_media::init_context(&window);
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        // Opened by RASTER: stay in the tray until RASTER asks to show it.
        #[cfg(desktop)]
        if crate::raster::active() {
            return Ok(());
        }
        window.show()?;
        window.set_focus()?;
        Ok(())
    }
}

pub const MINI_WINDOW: &str = "mini";

/// Opens the mini player (a small borderless window, always on top), or
/// closes it if it's open. Async: creating a window from a synchronous
/// command deadlocks on Windows.
#[tauri::command]
#[specta::specta]
pub async fn mini_player_toggle(app: tauri::AppHandle) -> AppResult<()> {
    use tauri::Manager;
    if let Some(w) = app.get_webview_window(MINI_WINDOW) {
        w.close()?;
        return Ok(());
    }
    // Phones have one window: the mini player is desktop only.
    #[cfg(mobile)]
    return Err(crate::error::AppError::new(
        crate::error::ErrorCode::NotReady,
        "the mini player is only available on desktop",
    ));
    #[cfg(desktop)]
    {
        tauri::WebviewWindowBuilder::new(&app, MINI_WINDOW, tauri::WebviewUrl::App("mini".into()))
            .title("Sonora")
            .inner_size(380.0, 120.0)
            .min_inner_size(280.0, 96.0)
            .decorations(false)
            .always_on_top(true)
            .resizable(true)
            .build()?;
        tracing::info!("mini player opened");
        Ok(())
    }
}
