//! Discovery commands: generated playlists and new releases for the home view.

use sonora_common::{AlbumSummary, Track};
use sonora_library::playlists::PlaylistInfo;
use tauri::State;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Daily mixes, weekly discovery and release radar (read-only playlists).
#[tauri::command]
#[specta::specta]
pub async fn discovery_mixes(state: State<'_, AppState>) -> AppResult<Vec<PlaylistInfo>> {
    crate::discovery::system_playlists(&state)
        .await
        .map_err(AppError::internal)
}

/// Releases from followed and most played artists, first seen in the last two weeks.
#[tauri::command]
#[specta::specta]
pub async fn discovery_new_releases(state: State<'_, AppState>) -> AppResult<Vec<AlbumSummary>> {
    crate::discovery::new_releases(&state)
        .await
        .map_err(AppError::internal)
}

/// "Recommended songs" under a playlist; `round` asks for other ones.
#[tauri::command]
#[specta::specta]
pub async fn playlist_recommendations(
    state: State<'_, AppState>,
    playlist_id: String,
    round: u32,
) -> AppResult<Vec<Track>> {
    crate::discovery::playlist_recommendations(&state, &playlist_id, round)
        .await
        .map_err(AppError::internal)
}

/// "Refresh" on the weekly discovery. Returns its number of songs.
#[tauri::command]
#[specta::specta]
pub async fn discovery_refresh_weekly(app: tauri::AppHandle) -> AppResult<u32> {
    crate::discovery::refresh_weekly(&app)
        .await
        .map(|n| n as u32)
        .map_err(AppError::internal)
}

/// Genres the listener plays, heaviest first (Explore orders its genres by it).
#[tauri::command]
#[specta::specta]
pub async fn taste_genres(app: tauri::AppHandle) -> AppResult<Vec<crate::taste::GenreWeight>> {
    crate::taste::genres(&app).await
}

/// "For you" shelves built from the listener's taste.
#[tauri::command]
#[specta::specta]
pub async fn taste_for_you(
    app: tauri::AppHandle,
    refresh: bool,
) -> AppResult<Vec<crate::taste::ForYouShelf>> {
    crate::taste::for_you(&app, refresh).await
}

/// Says a DJ line with the system's voice (Android: its WebView can't).
#[tauri::command]
#[specta::specta]
pub async fn dj_speak(text: String, spanish: bool) -> AppResult<()> {
    #[cfg(target_os = "android")]
    {
        tauri::async_runtime::spawn_blocking(move || crate::android_media::speak(&text, spanish))
            .await
            .map_err(|e| crate::error::AppError::internal(e.to_string()))?
            .map_err(|e| crate::error::AppError::internal(e.to_string()))?;
    }
    #[cfg(not(target_os = "android"))]
    let _ = (text, spanish);
    Ok(())
}

/// One section of the listener's Spotify home, with what's already in Sonora.
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct SpotifyHomeSection {
    pub title: String,
    pub items: Vec<SpotifyHomeItem>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct SpotifyHomeItem {
    #[serde(flatten)]
    pub item: sonora_sync::pathfinder::HomeItem,
    /// The local playlist linked to it, when the mirror already brought it.
    pub local_id: Option<String>,
}

/// Spotify's home, kept this long (it changes a few times a day).
const SPOTIFY_HOME_TTL: std::time::Duration = std::time::Duration::from_secs(3 * 3600);

type HomeCache = std::sync::Mutex<
    Option<(
        std::time::Instant,
        Vec<sonora_sync::pathfinder::HomeSection>,
    )>,
>;

/// The sections of the listener's Spotify home ("Hecho para ti", "Tus mixes
/// más escuchados"...), as Spotify divides them (PC with the web player
/// session connected).
#[tauri::command]
#[specta::specta]
pub async fn spotify_home(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    time_zone: String,
    refresh: bool,
) -> AppResult<Vec<SpotifyHomeSection>> {
    static CACHE: std::sync::OnceLock<HomeCache> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let cached = cache
        .lock()
        .ok()
        .and_then(|c| c.clone())
        .filter(|(at, _)| !refresh && at.elapsed() < SPOTIFY_HOME_TTL)
        .map(|(_, s)| s);
    let sections = match cached {
        Some(s) => s,
        None => {
            if !state.settings.lock().is_ok_and(|s| s.accounts.spotify_web) {
                return Ok(Vec::new());
            }
            let provider = crate::spotify_account::provider(&app)
                .map_err(|e| AppError::new(crate::error::ErrorCode::NotReady, e))?;
            let s = provider
                .home(&time_zone)
                .await
                .map_err(|e| AppError::new(crate::error::ErrorCode::Network, e.to_string()))?;
            if let Ok(mut c) = cache.lock() {
                *c = Some((std::time::Instant::now(), s.clone()));
            }
            s
        }
    };
    let db = state.db().await?;
    let linked = db.read(sonora_library::playlists::by_spotify_id)?;
    Ok(sections
        .into_iter()
        .map(|s| SpotifyHomeSection {
            title: s.title,
            items: s
                .items
                .into_iter()
                .map(|item| SpotifyHomeItem {
                    local_id: (item.kind == "playlist")
                        .then(|| linked.get(&item.id).cloned())
                        .flatten(),
                    item,
                })
                .collect(),
        })
        .collect())
}

/// Gets the DJ's lines ready in its natural voice (PC; downloads the voice
/// the first time). Errors only mean the system voice speaks instead.
#[tauri::command]
#[specta::specta]
pub async fn dj_voice_prepare(app: tauri::AppHandle, texts: Vec<String>) -> AppResult<()> {
    crate::dj_voice::prepare(&app, texts)
        .await
        .map_err(|e| crate::error::AppError::new(crate::error::ErrorCode::Network, e))
}

/// One line in the DJ's natural voice: a WAV file in base64, or `None` when
/// that voice isn't available (the system voice speaks).
#[tauri::command]
#[specta::specta]
pub async fn dj_voice_clip(app: tauri::AppHandle, text: String) -> AppResult<Option<String>> {
    Ok(crate::dj_voice::clip(&app, text).await)
}

/// Asks the DJ for a set ("algo tranquilo", "rock de los 2000"...; empty:
/// "for you"). `local` is the listener's clock (greetings, "in June").
#[tauri::command]
#[specta::specta]
pub async fn dj_request(
    app: tauri::AppHandle,
    text: String,
    local: crate::dj::LocalNow,
) -> AppResult<crate::dj::DjSet> {
    crate::dj::request(&app, &text, local).await
}
