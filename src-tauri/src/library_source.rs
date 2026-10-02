//! The library source the views show (docs/specs/base-platform.md, "Library
//! sources"): everything, only YouTube Music or only Spotify. Likes, saves
//! and new playlists go to every connected platform whatever the view (the
//! user's request of 2026-10-02: a like in Sonora is a like on Spotify and
//! on YouTube Music), and in the "all" view to Sonora as well.

use sonora_common::settings::LibrarySource;
use sonora_library::origins;

use crate::state::AppState;

fn source(state: &AppState) -> LibrarySource {
    state
        .settings
        .lock()
        .map(|s| s.library.source)
        .unwrap_or_default()
}

/// The origin the views are limited to, if any.
pub fn origin(state: &AppState) -> Option<&'static str> {
    match source(state) {
        LibrarySource::All => None,
        LibrarySource::Ytm => Some(origins::YTM),
        LibrarySource::Spotify => Some(origins::SPOTIFY),
    }
}

/// Platforms signed in right now.
pub fn connected(state: &AppState) -> Vec<&'static str> {
    let mut out = Vec::new();
    if state.ytm.as_ref().is_some_and(|y| y.client().has_session()) {
        out.push(origins::YTM);
    }
    if state
        .settings
        .lock()
        .is_ok_and(|s| s.accounts.spotify_user.is_some())
    {
        out.push(origins::SPOTIFY);
    }
    out
}

/// Where something the user adds now goes: every connected platform, plus
/// the view's own platform (or Sonora in the "all" view).
pub fn targets(state: &AppState) -> Vec<&'static str> {
    let mut all = vec![origin(state).unwrap_or(origins::SONORA)];
    for p in connected(state) {
        if !all.contains(&p) {
            all.push(p);
        }
    }
    all
}
