//! Icon in the notification area (desktop). With "close to the tray" on,
//! closing the window hides it and the music keeps playing; the icon brings
//! it back (click) and has play/pause, next, previous and quit.

use std::sync::Arc;

use sonora_common::settings::Language;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::player::Player;
use crate::state::AppState;

fn english(app: &AppHandle) -> bool {
    let lang = app
        .try_state::<AppState>()
        .and_then(|s| s.settings.lock().ok().map(|s| s.appearance.language))
        .unwrap_or_default();
    match lang {
        Language::En => true,
        Language::Es => false,
        Language::System => sys_locale_is_english(),
    }
}

fn sys_locale_is_english() -> bool {
    std::env::var("LANG")
        .map(|l| l.starts_with("en"))
        .unwrap_or(false)
}

/// Whether closing the main window only hides it.
pub fn closes_to_tray(app: &AppHandle) -> bool {
    app.try_state::<AppState>()
        .and_then(|s| s.settings.lock().ok().map(|s| s.appearance.close_to_tray))
        .unwrap_or(false)
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn player(app: &AppHandle) -> Option<Arc<Player>> {
    app.try_state::<Arc<Player>>().map(|p| p.inner().clone())
}

pub fn start(app: &AppHandle) -> tauri::Result<()> {
    let en = english(app);
    let label = |es: &'static str, en_text: &'static str| if en { en_text } else { es };
    let show = MenuItem::with_id(
        app,
        "show",
        label("Mostrar Sonora", "Show Sonora"),
        true,
        None::<&str>,
    )?;
    let toggle = MenuItem::with_id(
        app,
        "toggle",
        label("Reproducir / pausar", "Play / pause"),
        true,
        None::<&str>,
    )?;
    let next = MenuItem::with_id(app, "next", label("Siguiente", "Next"), true, None::<&str>)?;
    let previous = MenuItem::with_id(
        app,
        "previous",
        label("Anterior", "Previous"),
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", label("Salir", "Quit"), true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&show, &toggle, &next, &previous, &separator, &quit])?;
    let mut builder = TrayIconBuilder::with_id("sonora")
        .tooltip("Sonora")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "toggle" => {
                if let Some(p) = player(app) {
                    p.toggle();
                }
            }
            "next" => {
                if let Some(p) = player(app) {
                    p.next();
                }
            }
            "previous" => {
                if let Some(p) = player(app) {
                    p.previous();
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Keeps the playing song in the icon's tooltip.
pub fn follow_player(app: &AppHandle) {
    let Some(player) = player(app) else {
        return;
    };
    let handle = app.clone();
    let last = std::sync::Mutex::new(String::new());
    player.observe(move |view| {
        let text = view.current.as_ref().map_or_else(
            || "Sonora".to_owned(),
            |e| format!("{} — {}", e.track.title, e.track.artist_names()),
        );
        // Tooltips are limited to 128 characters on Windows.
        let text: String = text.chars().take(120).collect();
        let mut last = last.lock().unwrap_or_else(|p| p.into_inner());
        if *last != text
            && let Some(tray) = handle.tray_by_id("sonora")
        {
            let _ = tray.set_tooltip(Some(&text));
            *last = text;
        }
    });
}
