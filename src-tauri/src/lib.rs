#[cfg(target_os = "android")]
mod android_media;
mod catalog;
mod cloud_account;
mod cloud_social;
mod cloud_sync;
mod commands;
mod connect;
mod crash;
mod discord;
mod discovery;
mod dj;
mod dj_voice;
mod downloads;
mod enrich;
mod error;
mod events;
pub mod ipc;
mod library_source;
mod local_files;
mod lyrics;
#[cfg(not(target_os = "android"))]
mod media;
mod mirror;
pub mod perf;
mod player;
mod playlist_files;
mod protocols;
#[cfg(desktop)]
mod raster;
mod scrobble;
mod search_boost;
mod secrets;
mod shortcuts;
mod spotify_account;
mod spotify_web;
mod state;
mod sync_jobs;
mod taste;
#[cfg(desktop)]
mod tray;
mod tv;
mod video;
mod youtube_account;
mod ytm_account;

use sonora_common::paths::AppPaths;
use std::sync::Arc;

use tauri::Manager;

use crate::player::Player;

use crate::state::{AppState, DbState};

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

/// Opens the database and loads settings on a background thread, so startup
/// never waits for disk I/O. Commands that need the DB wait for it.
fn open_database(handle: tauri::AppHandle, path: Option<std::path::PathBuf>) {
    std::thread::spawn(move || {
        let state = handle.state::<AppState>();
        let Some(path) = path else {
            state.set_db(DbState::Failed("no app data directory".into()));
            return;
        };
        let started = std::time::Instant::now();
        // A restore staged from Settings replaces the database before it opens.
        match sonora_library::backup::apply_pending(&path) {
            Ok(true) => tracing::info!("restored the database from a backup"),
            Ok(false) => {}
            Err(e) => tracing::error!("could not apply the staged restore: {e}"),
        }
        let opened = sonora_library::Database::open(&path)
            .and_then(|db| db.read(sonora_library::settings::load).map(|s| (db, s)));
        match opened {
            Ok((db, settings)) => {
                state.apply_locale(&settings);
                state.apply_storage(&settings);
                shortcuts::apply(&handle, &settings.shortcuts);
                if let Some(player) = handle.try_state::<Arc<player::Player>>() {
                    if settings.playback.output_device.is_some() {
                        player.set_output_device(settings.playback.output_device.clone());
                    }
                    player.apply_audio_settings(&settings);
                }
                if let Ok(mut current) = state.settings.lock() {
                    *current = settings;
                }
                db.write_detached(|c| {
                    let purged = sonora_library::api_cache::purge_expired(
                        c,
                        sonora_common::cache::unix_now(),
                    )?;
                    let urls = sonora_library::stream_urls::purge_expired(
                        c,
                        sonora_common::cache::unix_now(),
                    )?;
                    tracing::debug!(purged, urls, "expired cache entries purged");
                    Ok(())
                });
                tracing::info!(
                    elapsed_ms = started.elapsed().as_millis() as u64,
                    "database ready"
                );
                let db = Arc::new(db);
                if let Some(player) = handle.try_state::<Arc<Player>>() {
                    player.restore(&db);
                }
                state.set_db(DbState::Ready(db));
            }
            Err(e) => {
                tracing::error!("cannot open database: {e}");
                state.set_db(DbState::Failed(e.to_string()));
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    perf::mark_process_start();
    crash::install_hook();
    let init = init_paths_and_logging();
    let probe = perf::probe_report_path();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting Sonora");

    #[cfg(desktop)]
    raster::mark_from_env();
    let ipc = ipc::builder();
    #[cfg(debug_assertions)]
    ipc::export_if_changed(&ipc);

    let builder = tauri::Builder::default();
    // A development build with its own data folder runs next to an
    // installed Sonora instead of handing over to it.
    #[cfg(desktop)]
    let separate = cfg!(debug_assertions) && std::env::var_os("SONORA_DATA_DIR").is_some();
    #[cfg(desktop)]
    let builder = if separate {
        builder
    } else {
        // Must be first: a second launch focuses this window instead of
        // starting another engine and opening the database twice.
        builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // RASTER asks a running Sonora for its bridge: answer without
            // stealing the screen from the game on the wall.
            if let Some(file) = raster::requested(&args) {
                raster::start(app, file);
                return;
            }
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
    };
    // Desktop only: global shortcuts and the updater.
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build());
    let result = builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .manage(AppState::new(init.as_ref().map(|(paths, _)| paths)))
        .register_asynchronous_uri_scheme_protocol("sonora", |ctx, request, responder| {
            let state = ctx.app_handle().state::<AppState>();
            let (images, covers) = (state.images.clone(), state.covers_dir.clone());
            let resolver = state.resolver.clone();
            tauri::async_runtime::spawn(async move {
                // Video mode: byte ranges of the muted video (see video.rs).
                if let Some(id) = request.uri().path().strip_prefix("/video/") {
                    let id = id.to_owned();
                    responder.respond(video::handle(resolver, &id, &request).await);
                    return;
                }
                responder.respond(protocols::handle(images, covers, request).await);
            });
        })
        .invoke_handler(ipc.invoke_handler())
        .setup(move |app| {
            perf::mark_window_created();
            ipc.mount_events(app);
            if let Some(report) = probe.clone() {
                perf::start_probe(app.handle().clone(), report);
            }
            let db_path = init.as_ref().map(|(paths, _)| paths.database());
            if let Some((paths, guard)) = init {
                app.manage(paths);
                app.manage(guard);
            }
            let state = app.state::<AppState>();
            match Player::new(
                app.handle().clone(),
                state.resolver.clone(),
                state.audio_cache.clone(),
                state.db_watch(),
            ) {
                Ok(player) => {
                    player.spawn_persistence();
                    app.manage(player);
                }
                Err(e) => tracing::error!("audio engine unavailable: {e}"),
            }
            open_database(app.handle().clone(), db_path);
            perf::soak::start_if_requested(app.handle());
            // Phones use the Android media session instead of souvlaki.
            #[cfg(not(target_os = "android"))]
            media::start(app.handle());
            #[cfg(target_os = "android")]
            android_media::start(app.handle());
            discord::start(app.handle());
            enrich::start(app.handle());
            // A development build can run isolated from the real accounts
            // (SONORA_ISOLATED=1): no Connect, cloud, mirror or account
            // syncs, so testing never touches the user's music or devices.
            let isolated = cfg!(debug_assertions) && std::env::var_os("SONORA_ISOLATED").is_some();
            if isolated {
                tracing::warn!("isolated development build: account services are off");
            } else {
                mirror::start(app.handle());
                cloud_account::start(app.handle());
                cloud_sync::start(app.handle());
                cloud_social::start_presence(app.handle());
                cloud_social::resume_jam(app.handle());
                connect::start(app.handle());
                ytm_account::start(app.handle().clone());
                sync_jobs::start_background(app.handle().clone());
            }
            discovery::start(app.handle().clone());
            taste::start(app.handle());
            let local = local_files::LocalLibrary::new(app.handle().clone());
            local.start();
            app.manage(local);
            app.manage(tv::Tv::default());
            let scrobbler = scrobble::Scrobbler::new(app.handle().clone());
            scrobbler.start();
            app.manage(scrobbler);
            let downloader = downloads::Downloader::new(app.handle().clone());
            downloader.start();
            app.manage(downloader);
            commands::tools::spawn_tool_maintenance(&app.state::<AppState>());
            #[cfg(desktop)]
            match tray::start(app.handle()) {
                Ok(()) => tray::follow_player(app.handle()),
                Err(e) => tracing::warn!("no tray icon: {e}"),
            }
            // Opened by RASTER: the bridge, and no window until someone asks for it.
            #[cfg(desktop)]
            if let Some(file) = raster::requested(std::env::args()) {
                raster::start(app.handle(), file);
            }
            #[cfg(desktop)]
            if let Some(w) = app.get_webview_window("main") {
                fit_to_monitor(&w);
            }
            // Safety net: if the UI never reports ready (e.g. a JS crash), show the window anyway.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(5));
                #[cfg(desktop)]
                if raster::active() {
                    return;
                }
                if let Some(w) = handle.get_webview_window("main")
                    && !w.is_visible().unwrap_or(true)
                {
                    tracing::warn!("app_ready not received after 5 s; showing window");
                    let _ = w.show();
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window can keep the music playing in the tray.
            #[cfg(desktop)]
            if window.label() == "main"
                && let tauri::WindowEvent::CloseRequested { api, .. } = event
                && (tray::closes_to_tray(window.app_handle()) || raster::active())
                && window.app_handle().tray_by_id("sonora").is_some()
            {
                api.prevent_close();
                let _ = window.hide();
                return;
            }
            // The mini player never outlives the main window.
            if window.label() == "main"
                && matches!(event, tauri::WindowEvent::Destroyed)
                && let Some(mini) = window
                    .app_handle()
                    .get_webview_window(commands::app::MINI_WINDOW)
            {
                let _ = mini.close();
            }
        })
        .build(tauri::generate_context!())
        .map(|app| {
            app.run(|handle, event| {
                if let tauri::RunEvent::Exit = event {
                    // Tell the other devices right away that this one is gone.
                    let h = handle.clone();
                    let _ = tauri::async_runtime::block_on(async move {
                        tokio::time::timeout(std::time::Duration::from_secs(2), connect::leave(&h))
                            .await
                    });
                    if let Some(player) = handle.try_state::<Arc<Player>>() {
                        player.save_now();
                    }
                    if let Some(cache) = &handle.state::<AppState>().audio_cache
                        && let Err(e) = cache.flush()
                    {
                        tracing::warn!("cannot save audio cache index: {e}");
                    }
                }
            });
        });
    if let Err(e) = result {
        tracing::error!("error while running Sonora: {e}");
        eprintln!("error while running Sonora: {e}");
        std::process::exit(1);
    }
}

/// Small screens (e.g. 1366×768): the default window would overflow the work area and hide the
/// player bar, so maximize instead.
#[cfg(desktop)]
fn fit_to_monitor(window: &tauri::WebviewWindow) {
    let (Ok(Some(monitor)), Ok(size)) = (window.current_monitor(), window.outer_size()) else {
        return;
    };
    let area = monitor.work_area().size;
    if size.width > area.width || size.height > area.height {
        let _ = window.maximize();
    }
}
