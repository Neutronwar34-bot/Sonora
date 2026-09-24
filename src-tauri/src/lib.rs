use sonora_common::paths::AppPaths;
use tauri::Manager;

/// Called by the UI after the shell's first paint. Shows the main window,
/// which is created hidden to avoid a white flash on startup.
#[tauri::command]
fn app_ready(window: tauri::WebviewWindow) -> Result<(), String> {
    window.show().map_err(|e| e.to_string())?;
    window.set_focus().map_err(|e| e.to_string())
}

/// Resolves app directories and starts logging. Failures are reported on
/// stderr but never prevent the app from starting.
fn init_paths_and_logging() -> Option<(AppPaths, sonora_common::logging::Guard)> {
    let paths = match AppPaths::resolve().and_then(|p| p.ensure().map(|()| p)) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("cannot prepare app directories: {e}");
            return None;
        }
    };
    let guard = match sonora_common::logging::init(&paths.logs()) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("cannot init logging: {e}");
            return None;
        }
    };
    Some((paths, guard))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let init = init_paths_and_logging();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting Sonora");

    let result = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![app_ready])
        .setup(move |app| {
            if let Some((paths, guard)) = init {
                app.manage(paths);
                app.manage(guard);
            }
            // Safety net: if the UI never reports ready (e.g. a JS crash), show the window anyway.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(5));
                if let Some(w) = handle.get_webview_window("main") {
                    if !w.is_visible().unwrap_or(true) {
                        tracing::warn!("app_ready not received after 5 s; showing window");
                        let _ = w.show();
                    }
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(e) = result {
        tracing::error!("error while running Sonora: {e}");
        eprintln!("error while running Sonora: {e}");
        std::process::exit(1);
    }
}
