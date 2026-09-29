//! Crash notes: a panic (which aborts the release build) writes its message
//! and location to `<logs>/last-crash.txt`; the next start shows it once, so
//! the user can report what happened (on a phone there is no console).

use sonora_common::paths::AppPaths;

const FILE: &str = "last-crash.txt";

fn path() -> Option<std::path::PathBuf> {
    AppPaths::resolve().ok().map(|p| p.logs().join(FILE))
}

/// Keeps the default hook (stderr, logcat) and also writes the crash note.
pub fn install_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic".into());
        let thread = std::thread::current().name().unwrap_or("?").to_owned();
        let note = format!(
            "Sonora {} [{thread}] {message} ({place})",
            env!("CARGO_PKG_VERSION")
        );
        tracing::error!("{note}");
        if let Some(p) = path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(p, &note);
        }
        default(info);
    }));
}

/// The note of the last crash, removed once read.
#[tauri::command]
#[specta::specta]
pub fn last_crash() -> Option<String> {
    let p = path()?;
    let note = std::fs::read_to_string(&p).ok()?;
    let _ = std::fs::remove_file(p);
    Some(note)
}
