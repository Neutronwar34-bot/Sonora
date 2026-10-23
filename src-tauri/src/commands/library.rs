//! Library commands (see `docs/specs/library.md`). Every write emits
//! `LibraryChanged` so all views refresh at once.

use sonora_common::{AlbumSummary, ArtistSummary, Track};
use sonora_library::likes::PlayEntry;
use sonora_library::playlists::{self, PlaylistFolder, PlaylistInfo, PlaylistItem};
use sonora_library::query::{self, TrackFilter, TrackSort};
use sonora_library::{Connection, collection, likes, origins};
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::events::{LibraryChanged, LibraryScope};
use crate::library_source;
use crate::state::AppState;

/// Liked tracks stay in the audio cache much longer than the rest.
const LIKED_CACHE_BONUS_S: i64 = 30 * 24 * 3600;
/// Custom covers larger than this are rejected (the UI resizes them first).
pub(crate) const MAX_COVER_BYTES: usize = 4 * 1024 * 1024;
/// Tracks per call, like the queue commands.
const MAX_TRACKS: usize = 500;

async fn read<R: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(&Connection) -> sonora_library::Result<R> + Send + 'static,
) -> AppResult<R> {
    let db = state.db().await?;
    Ok(tauri::async_runtime::spawn_blocking(move || db.read(f))
        .await
        .map_err(|e| AppError::internal(e.to_string()))??)
}

async fn write<R: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(&mut Connection) -> sonora_library::Result<R> + Send + 'static,
) -> AppResult<R> {
    Ok(state.db().await?.write(f).await?)
}

fn changed(app: &AppHandle, scope: LibraryScope, playlist_id: Option<&str>) {
    let event = LibraryChanged {
        scope,
        playlist_id: playlist_id.map(str::to_owned),
    };
    if let Err(e) = event.emit(app) {
        tracing::warn!("cannot emit library-changed: {e}");
    }
}

fn check_tracks(tracks: &[Track]) -> AppResult<()> {
    if tracks.len() > MAX_TRACKS {
        return Err(AppError::new(
            ErrorCode::InvalidInput,
            format!("at most {MAX_TRACKS} tracks per call"),
        ));
    }
    Ok(())
}

/// Instant local search (FTS5) over the library, best matches first.
#[tauri::command]
#[specta::specta]
pub async fn lib_search(
    state: State<'_, AppState>,
    query: String,
    limit: u32,
) -> AppResult<Vec<Track>> {
    read(&state, move |c| {
        sonora_library::search::search_local(c, &query, limit)
    })
    .await
}

// --- Likes, history and range queries -------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn lib_liked_ids(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    let origin = library_source::origin(&state);
    read(&state, move |c| likes::liked_ids_on(c, origin)).await
}

#[tauri::command]
#[specta::specta]
pub async fn lib_set_liked(
    app: AppHandle,
    state: State<'_, AppState>,
    track: Track,
    liked: bool,
) -> AppResult<()> {
    let id = track.video_id.clone();
    let targets = library_source::targets(&state);
    let everywhere = library_source::origin(&state).is_none();
    let to_ytm = targets.contains(&origins::YTM);
    let kept = write(&state, move |c| {
        if everywhere && !liked {
            likes::set_liked(c, &track, false)?;
            return Ok(false);
        }
        let mut kept = false;
        for origin in &targets {
            kept = likes::set_liked_on(c, &track, origin, liked)?;
        }
        Ok(kept)
    })
    .await?;
    // YouTube Music hears about likes of its own view (and of the "all" view).
    if to_ytm || (everywhere && !liked) {
        crate::ytm_account::push_like(&app, id.clone(), liked);
    }
    let liked = liked || kept;
    if let Some(cache) = &state.audio_cache {
        cache.set_bonus(&id, if liked { LIKED_CACHE_BONUS_S } else { 0 });
    }
    changed(&app, LibraryScope::Likes, None);
    Ok(())
}

/// Likes or unlikes many tracks at once (up to 500 per call): one database
/// write and one refresh, instead of one per track.
#[tauri::command]
#[specta::specta]
pub async fn lib_set_liked_many(
    app: AppHandle,
    state: State<'_, AppState>,
    tracks: Vec<Track>,
    liked: bool,
) -> AppResult<u32> {
    if tracks.len() > 500 {
        return Err(AppError::new(
            ErrorCode::InvalidInput,
            "more than 500 tracks",
        ));
    }
    let ids: Vec<String> = tracks.iter().map(|t| t.video_id.clone()).collect();
    let targets = library_source::targets(&state);
    let everywhere = library_source::origin(&state).is_none();
    let to_ytm = targets.contains(&origins::YTM);
    let kept = write(&state, move |c| {
        let on: Vec<&str> = if everywhere && !liked {
            Vec::new()
        } else {
            targets.clone()
        };
        likes::set_liked_many(c, &tracks, &on, liked)
    })
    .await?;
    if to_ytm || (everywhere && !liked) {
        if liked {
            crate::ytm_account::push_likes(&app, ids.clone());
        } else {
            for id in &ids {
                crate::ytm_account::push_like(&app, id.clone(), false);
            }
        }
    }
    if let Some(cache) = &state.audio_cache {
        for (id, k) in ids.iter().zip(&kept) {
            cache.set_bonus(id, if liked || *k { LIKED_CACHE_BONUS_S } else { 0 });
        }
    }
    changed(&app, LibraryScope::Likes, None);
    Ok(ids.len() as u32)
}

#[tauri::command]
#[specta::specta]
pub async fn lib_tracks_count(state: State<'_, AppState>, filter: TrackFilter) -> AppResult<u32> {
    let filter = scoped(&state, filter);
    read(&state, move |c| query::tracks_count(c, &filter)).await
}

/// Liked songs follow the library source.
fn scoped(state: &AppState, mut filter: TrackFilter) -> TrackFilter {
    if filter.liked && filter.origin.is_none() {
        filter.origin = library_source::origin(state).map(str::to_owned);
    }
    filter
}

/// Rows `offset..offset + limit` of the filtered library (for virtualized lists).
#[tauri::command]
#[specta::specta]
pub async fn lib_tracks_range(
    state: State<'_, AppState>,
    filter: TrackFilter,
    sort: TrackSort,
    offset: u32,
    limit: u32,
) -> AppResult<Vec<Track>> {
    let filter = scoped(&state, filter);
    read(&state, move |c| {
        query::tracks_range(c, &filter, sort, offset, limit)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn lib_recent_plays(
    state: State<'_, AppState>,
    offset: u32,
    limit: u32,
) -> AppResult<Vec<PlayEntry>> {
    read(&state, move |c| likes::recent_plays(c, offset, limit)).await
}

/// What the listener hid (songs, artists) and the explicit filter.
#[tauri::command]
#[specta::specta]
pub async fn lib_hidden(state: State<'_, AppState>) -> AppResult<sonora_library::hidden::Hidden> {
    read(&state, sonora_library::hidden::get).await
}

/// Hides a song ("Ocultar canción") or shows it again.
#[tauri::command]
#[specta::specta]
pub async fn lib_hide_track(
    state: State<'_, AppState>,
    track: Track,
    hide: bool,
) -> AppResult<sonora_library::hidden::Hidden> {
    write(&state, move |c| {
        sonora_library::hidden::set_track(c, &track, hide)
    })
    .await
}

/// "No me interesa este artista" (or allows it again).
#[tauri::command]
#[specta::specta]
pub async fn lib_hide_artist(
    state: State<'_, AppState>,
    name: String,
    hide: bool,
) -> AppResult<sonora_library::hidden::Hidden> {
    write(&state, move |c| {
        sonora_library::hidden::set_artist(c, &name, hide)
    })
    .await
}

/// Leaves explicit songs out (or lets them play again).
#[tauri::command]
#[specta::specta]
pub async fn lib_set_hide_explicit(
    state: State<'_, AppState>,
    on: bool,
) -> AppResult<sonora_library::hidden::Hidden> {
    write(&state, move |c| sonora_library::hidden::set_explicit(c, on)).await
}

/// What the listener played from most recently (playlists, albums,
/// artists, DJ sessions), newest first.
#[tauri::command]
#[specta::specta]
pub async fn lib_recent_contexts(
    state: State<'_, AppState>,
    limit: u32,
) -> AppResult<Vec<playlists::RecentContext>> {
    read(&state, move |c| playlists::recent_contexts(c, limit)).await
}

/// Playlists made more than once (same name): the one kept and its copies.
#[tauri::command]
#[specta::specta]
pub async fn lib_duplicate_playlists(
    state: State<'_, AppState>,
) -> AppResult<Vec<playlists::DuplicateGroup>> {
    read(&state, playlists::duplicate_groups).await
}

/// One group to join: the playlist kept and the copies joined into it.
#[derive(Debug, Clone, serde::Deserialize, specta::Type)]
pub struct MergeRequest {
    pub keep_id: String,
    pub copy_ids: Vec<String>,
}

/// Joins duplicate playlists (asked by the listener, who reviews the groups
/// first): the copies' songs go to the kept one and the copies leave the
/// library and the account's cloud, so the cloud sync doesn't bring them
/// back. Spotify and YouTube Music are never touched. Returns how many
/// copies were removed.
#[tauri::command]
#[specta::specta]
pub async fn lib_merge_duplicates(
    app: AppHandle,
    state: State<'_, AppState>,
    groups: Vec<MergeRequest>,
) -> AppResult<u32> {
    let removed: u32 = groups.iter().map(|g| g.copy_ids.len() as u32).sum();
    let cloud_ids = write(&state, move |c| {
        let mut all = Vec::new();
        for g in &groups {
            all.extend(playlists::merge_duplicates(c, &g.keep_id, &g.copy_ids)?);
        }
        Ok(all)
    })
    .await?;
    if let Ok(cloud) = crate::cloud_account::cloud(&app)
        && cloud.user_id().is_some()
    {
        for id in &cloud_ids {
            let filter = format!("id={}", sonora_cloud::eq(id));
            if let Err(e) = cloud
                .update(
                    "playlists",
                    &filter,
                    &serde_json::json!({ "deleted": true }),
                )
                .await
            {
                tracing::warn!("joined copy left in the cloud: {e}");
            }
        }
    }
    changed(&app, LibraryScope::Playlists, None);
    Ok(removed)
}

/// Playlists that already have all of these songs (marked in the picker).
#[tauri::command]
#[specta::specta]
pub async fn lib_playlists_containing(
    state: State<'_, AppState>,
    track_ids: Vec<String>,
) -> AppResult<Vec<String>> {
    read(&state, move |c| playlists::containing(c, &track_ids)).await
}

/// Ids of the playlists played most recently, newest first.
#[tauri::command]
#[specta::specta]
pub async fn lib_recent_playlists(
    state: State<'_, AppState>,
    limit: u32,
) -> AppResult<Vec<String>> {
    read(&state, move |c| playlists::recently_played(c, limit)).await
}

/// Listening statistics for `[from, to)` (Unix seconds); `offset_min` is the
/// local time zone in minutes east of UTC, for hours and days.
#[tauri::command]
#[specta::specta]
pub async fn stats_summary(
    state: State<'_, AppState>,
    from: i64,
    to: i64,
    offset_min: i32,
) -> AppResult<sonora_library::stats::Summary> {
    read(&state, move |c| {
        sonora_library::stats::summary(c, from, to, offset_min)
    })
    .await
}

// --- Saved albums and followed artists -------------------------------------

/// Saves or un-saves an album in the library.
#[tauri::command]
#[specta::specta]
pub async fn lib_album_set_saved(
    app: AppHandle,
    state: State<'_, AppState>,
    album: AlbumSummary,
    playlist_id: Option<String>,
    saved: bool,
) -> AppResult<()> {
    let targets = library_source::targets(&state);
    let everywhere = library_source::origin(&state).is_none();
    write(&state, move |c| {
        if everywhere && !saved {
            return collection::set_album_saved(c, &album, playlist_id.as_deref(), false);
        }
        if saved && !collection::is_album_saved(c, &album.id)? {
            collection::set_album_saved(c, &album, playlist_id.as_deref(), true)?;
            origins::clear(c, origins::ALBUM, &album.id)?;
        }
        for origin in &targets {
            collection::set_album_saved_on(c, &album, origin, saved)?;
        }
        Ok(())
    })
    .await?;
    changed(&app, LibraryScope::Albums, None);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn lib_album_is_saved(state: State<'_, AppState>, id: String) -> AppResult<bool> {
    read(&state, move |c| collection::is_album_saved(c, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn lib_saved_albums(state: State<'_, AppState>) -> AppResult<Vec<AlbumSummary>> {
    let origin = library_source::origin(&state);
    read(&state, move |c| collection::saved_albums_on(c, origin)).await
}

/// Follows or unfollows an artist.
#[tauri::command]
#[specta::specta]
pub async fn lib_artist_set_followed(
    app: AppHandle,
    state: State<'_, AppState>,
    artist: ArtistSummary,
    followed: bool,
) -> AppResult<()> {
    let targets = library_source::targets(&state);
    let everywhere = library_source::origin(&state).is_none();
    write(&state, move |c| {
        if everywhere && !followed {
            return collection::set_artist_followed(c, &artist, false);
        }
        for origin in &targets {
            collection::set_artist_followed_on(c, &artist, origin, followed)?;
        }
        Ok(())
    })
    .await?;
    changed(&app, LibraryScope::Artists, None);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn lib_artist_is_followed(state: State<'_, AppState>, id: String) -> AppResult<bool> {
    read(&state, move |c| collection::is_artist_followed(c, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn lib_followed_artists(state: State<'_, AppState>) -> AppResult<Vec<ArtistSummary>> {
    let origin = library_source::origin(&state);
    read(&state, move |c| collection::followed_artists_on(c, origin)).await
}

// --- Playlists ---------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub async fn lib_playlists(state: State<'_, AppState>) -> AppResult<Vec<PlaylistInfo>> {
    let origin = library_source::origin(&state);
    let all = read(&state, playlists::list).await?;
    Ok(match origin {
        None => all,
        Some(o) => all
            .into_iter()
            .filter(|p| p.origins.iter().any(|x| x == o))
            .collect(),
    })
}

/// Copies the likes of one platform to another: Spotify receives them
/// through the mirror, YouTube Music one by one in the background. Returns
/// how many are copied.
#[tauri::command]
#[specta::specta]
pub async fn lib_copy_likes(
    app: AppHandle,
    state: State<'_, AppState>,
    from: String,
    to: String,
) -> AppResult<u32> {
    let known = [origins::SONORA, origins::YTM, origins::SPOTIFY];
    if !known.contains(&from.as_str()) || !known.contains(&to.as_str()) || from == to {
        return Err(AppError::new(ErrorCode::InvalidInput, "unknown platform"));
    }
    if !library_source::connected(&state).contains(&to.as_str()) {
        return Err(AppError::new(
            ErrorCode::InvalidInput,
            "platform not connected",
        ));
    }
    let target = to.clone();
    let ids = write(&state, move |c| {
        let have: std::collections::HashSet<String> = origins::ids(c, origins::LIKE, &target)?
            .into_iter()
            .collect();
        let liked: std::collections::HashSet<String> = likes::liked_ids(c)?.into_iter().collect();
        let todo: Vec<String> = origins::ids(c, origins::LIKE, &from)?
            .into_iter()
            .filter(|id| !have.contains(id) && liked.contains(id) && !id.starts_with("local:"))
            .collect();
        for id in &todo {
            origins::add(c, origins::LIKE, id, &target)?;
        }
        Ok(todo)
    })
    .await?;
    if ids.is_empty() {
        return Ok(0);
    }
    let n = ids.len() as u32;
    if to == origins::YTM {
        crate::ytm_account::push_likes(&app, ids);
    } else if let Some(m) = app.try_state::<std::sync::Arc<crate::mirror::Mirror>>() {
        m.kick();
    }
    changed(&app, LibraryScope::Likes, None);
    Ok(n)
}

/// Uploads a playlist to YouTube Music or Spotify: Spotify keeps it in
/// sync from then on (the mirror creates it there); YouTube Music gets a
/// copy through an export job, which links the two.
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_upload(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    platform: String,
) -> AppResult<()> {
    let pid = id.clone();
    let info = read(&state, move |c| playlists::get(c, &pid))
        .await?
        .ok_or_else(|| AppError::new(ErrorCode::NotFound, "no such playlist"))?;
    upload(&app, &state, &info, &platform).await?;
    changed(&app, LibraryScope::Playlists, Some(&id));
    Ok(())
}

async fn upload(
    app: &AppHandle,
    state: &AppState,
    info: &PlaylistInfo,
    platform: &str,
) -> AppResult<()> {
    if info.origins.iter().any(|o| o == platform) {
        return Ok(());
    }
    match platform {
        origins::SPOTIFY => {
            let pid = info.id.clone();
            write(state, move |c| {
                origins::add(c, origins::PLAYLIST, &pid, origins::SPOTIFY)
            })
            .await?;
            if let Some(m) = app.try_state::<std::sync::Arc<crate::mirror::Mirror>>() {
                m.kick();
            }
        }
        origins::YTM => {
            let pid = info.id.clone();
            write(state, move |c| {
                origins::add(c, origins::PLAYLIST, &pid, origins::YTM)
            })
            .await?;
            crate::sync_jobs::start(app, "export", "ytm", &info.id, &info.name, false)
                .await
                .map_err(|e| AppError::new(ErrorCode::Network, e))?;
        }
        other => {
            return Err(AppError::new(
                ErrorCode::InvalidInput,
                format!("unknown platform {other}"),
            ));
        }
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_get(
    state: State<'_, AppState>,
    id: String,
) -> AppResult<Option<PlaylistInfo>> {
    read(&state, move |c| playlists::get(c, &id)).await
}

/// Creates a playlist, optionally with initial tracks, and returns it.
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_create(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    description: Option<String>,
    tracks: Vec<Track>,
) -> AppResult<PlaylistInfo> {
    check_tracks(&tracks)?;
    let info = write(&state, move |c| {
        let id = playlists::create(c, &name, description.as_deref())?;
        playlists::add_items(c, &id, &tracks, None)?;
        playlists::get(c, &id)?
            .ok_or_else(|| sonora_library::Error::Other("playlist vanished".into()))
    })
    .await?;
    // A new playlist lives on every connected platform too.
    for platform in library_source::targets(&state)
        .into_iter()
        .filter(|p| *p != origins::SONORA)
    {
        if let Err(e) = upload(&app, &state, &info, platform).await {
            tracing::warn!(platform, "new playlist not uploaded: {}", e.message);
        }
    }
    changed(&app, LibraryScope::Playlists, Some(&info.id));
    Ok(info)
}

/// Renames and/or changes the description (empty description clears it).
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_update(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    name: Option<String>,
    description: Option<String>,
) -> AppResult<()> {
    let pid = id.clone();
    write(&state, move |c| {
        playlists::update(c, &id, name.as_deref(), description.as_deref())
    })
    .await?;
    changed(&app, LibraryScope::Playlists, Some(&pid));
    Ok(())
}

pub(crate) fn cover_extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Some("jpg"),
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("webp"),
        _ => None,
    }
}

/// Sets a custom cover from image bytes (JPEG/PNG/WebP), or removes it with
/// `None`. Returns the new cover file name, served at `sonora://…/cover/<name>`.
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_set_cover(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    image: Option<Vec<u8>>,
) -> AppResult<Option<String>> {
    let dir = state
        .covers_dir
        .clone()
        .ok_or_else(|| AppError::new(ErrorCode::NotReady, "no data directory"))?;
    let name = match &image {
        Some(bytes) => {
            if bytes.len() > MAX_COVER_BYTES {
                return Err(AppError::new(ErrorCode::InvalidInput, "image too large"));
            }
            let ext = cover_extension(bytes)
                .ok_or_else(|| AppError::new(ErrorCode::InvalidInput, "unsupported image"))?;
            // A fresh name per upload lets the protocol cache responses forever.
            Some(format!("{}.{ext}", playlists::new_id()))
        }
        None => None,
    };
    let previous = {
        let id = id.clone();
        read(&state, move |c| playlists::get(c, &id)).await?
    }
    .and_then(|p| p.cover_path);
    if let (Some(name), Some(bytes)) = (&name, image) {
        let path = dir.join(name);
        tauri::async_runtime::spawn_blocking(move || std::fs::write(path, bytes))
            .await
            .map_err(|e| AppError::internal(e.to_string()))?
            .map_err(|e| AppError::internal(format!("cannot save cover: {e}")))?;
    }
    let (pid, stored) = (id.clone(), name.clone());
    write(&state, move |c| {
        playlists::set_cover(c, &pid, stored.as_deref())
    })
    .await?;
    if let Some(old) = previous {
        let _ = std::fs::remove_file(dir.join(old));
    }
    changed(&app, LibraryScope::Playlists, Some(&id));
    Ok(name)
}

#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_set_pinned(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    pinned: bool,
) -> AppResult<()> {
    write(&state, move |c| playlists::set_pinned(c, &id, pinned)).await?;
    changed(&app, LibraryScope::Playlists, None);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<()> {
    let pid = id.clone();
    let cover = write(&state, move |c| {
        let cover = playlists::get(c, &id)?.and_then(|p| p.cover_path);
        playlists::delete(c, &id)?;
        Ok(cover)
    })
    .await?;
    if let (Some(dir), Some(name)) = (&state.covers_dir, cover) {
        let _ = std::fs::remove_file(dir.join(name));
    }
    changed(&app, LibraryScope::Playlists, Some(&pid));
    Ok(())
}

/// Copies a playlist with its items; `name` comes localized from the UI.
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_duplicate(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> AppResult<PlaylistInfo> {
    let info = write(&state, move |c| {
        let new = playlists::duplicate(c, &id, &name)?;
        playlists::get(c, &new)?
            .ok_or_else(|| sonora_library::Error::Other("playlist vanished".into()))
    })
    .await?;
    changed(&app, LibraryScope::Playlists, Some(&info.id));
    Ok(info)
}

/// Reorders the sidebar: puts `id` between `prev` and `next`.
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_move(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    prev: Option<String>,
    next: Option<String>,
) -> AppResult<()> {
    write(&state, move |c| {
        playlists::move_playlist(c, &id, prev.as_deref(), next.as_deref())
    })
    .await?;
    changed(&app, LibraryScope::Playlists, None);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_items(
    state: State<'_, AppState>,
    id: String,
    offset: u32,
    limit: u32,
) -> AppResult<Vec<PlaylistItem>> {
    read(&state, move |c| {
        playlists::items_range(c, &id, offset, limit)
    })
    .await
}

/// Adds tracks at display `index` (or at the end); returns how many. Playlists
/// kept downloaded queue the new tracks too.
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_add(
    app: AppHandle,
    state: State<'_, AppState>,
    downloader: State<'_, std::sync::Arc<crate::downloads::Downloader>>,
    id: String,
    tracks: Vec<Track>,
    index: Option<u32>,
) -> AppResult<u32> {
    check_tracks(&tracks)?;
    let pid = id.clone();
    let added = tracks.clone();
    let (n, keep) = write(&state, move |c| {
        let n = playlists::add_items(c, &id, &tracks, index)?;
        Ok((n, playlists::keeps_downloaded(c, &id)?))
    })
    .await?;
    changed(&app, LibraryScope::PlaylistItems, Some(&pid));
    if keep {
        let collection = format!("playlist:{pid}");
        let items = added
            .into_iter()
            .map(|track| sonora_library::downloads::NewDownload {
                track,
                track_no: None,
                album_artist: None,
                collection: Some(collection.clone()),
            })
            .collect();
        super::downloads::enqueue(&app, &state, &downloader, items).await?;
    }
    Ok(n)
}

#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    item_ids: Vec<i64>,
) -> AppResult<()> {
    let pid = id.clone();
    write(&state, move |c| playlists::remove_items(c, &id, &item_ids)).await?;
    changed(&app, LibraryScope::PlaylistItems, Some(&pid));
    Ok(())
}

/// Moves an item between `prev` and `next` (item ids; `None` = start/end).
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_move_item(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    item_id: i64,
    prev: Option<i64>,
    next: Option<i64>,
) -> AppResult<()> {
    let pid = id.clone();
    write(&state, move |c| {
        playlists::move_item(c, &id, item_id, prev, next)
    })
    .await?;
    changed(&app, LibraryScope::PlaylistItems, Some(&pid));
    Ok(())
}

/// Saves a remote playlist as a local copy (idempotent); returns its local id.
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_import_remote(
    app: AppHandle,
    state: State<'_, AppState>,
    remote_id: String,
    name: String,
    description: Option<String>,
    tracks: Vec<Track>,
) -> AppResult<String> {
    // Whole playlists can exceed the per-call cap; they're written in one go here.
    let id = write(&state, move |c| {
        playlists::import_remote(c, &remote_id, &name, description.as_deref(), &tracks)
    })
    .await?;
    changed(&app, LibraryScope::Playlists, Some(&id));
    Ok(id)
}

#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_find_remote(
    state: State<'_, AppState>,
    remote_id: String,
) -> AppResult<Option<String>> {
    read(&state, move |c| playlists::find_by_remote(c, &remote_id)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_formats_by_magic_bytes() {
        assert_eq!(cover_extension(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(cover_extension(b"\x89PNG\r\n"), Some("png"));
        assert_eq!(cover_extension(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(cover_extension(b"<svg>"), None);
    }
}

/// Recent searches starting with `prefix`, newest first.
#[tauri::command]
#[specta::specta]
pub async fn search_history_list(
    state: State<'_, AppState>,
    prefix: String,
    limit: u32,
) -> AppResult<Vec<String>> {
    read(&state, move |c| {
        sonora_library::search_history::recent(c, &prefix, limit)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn search_history_remove(state: State<'_, AppState>, query: String) -> AppResult<()> {
    write(&state, move |c| {
        sonora_library::search_history::remove(c, &query)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn search_history_clear(state: State<'_, AppState>) -> AppResult<()> {
    write(&state, |c| sonora_library::search_history::clear(c)).await
}

/// Sidebar folders.
#[tauri::command]
#[specta::specta]
pub async fn lib_folders(state: State<'_, AppState>) -> AppResult<Vec<PlaylistFolder>> {
    read(&state, playlists::folders).await
}

#[tauri::command]
#[specta::specta]
pub async fn lib_folder_create(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    parent: Option<String>,
) -> AppResult<String> {
    let id = write(&state, move |c| {
        playlists::create_folder(c, &name, parent.as_deref())
    })
    .await?;
    changed(&app, LibraryScope::Playlists, None);
    Ok(id)
}

#[tauri::command]
#[specta::specta]
pub async fn lib_folder_rename(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> AppResult<()> {
    write(&state, move |c| playlists::rename_folder(c, &id, &name)).await?;
    changed(&app, LibraryScope::Playlists, None);
    Ok(())
}

/// Deletes a folder; its playlists stay (they move up a level).
#[tauri::command]
#[specta::specta]
pub async fn lib_folder_delete(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<()> {
    write(&state, move |c| playlists::delete_folder(c, &id)).await?;
    changed(&app, LibraryScope::Playlists, None);
    Ok(())
}

/// Moves a playlist into a folder (`None`: out of any folder).
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_set_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    folder: Option<String>,
) -> AppResult<()> {
    write(&state, move |c| {
        playlists::set_folder(c, &id, folder.as_deref())
    })
    .await?;
    changed(&app, LibraryScope::Playlists, None);
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct LocalScanStatus {
    pub scanning: bool,
    pub last: Option<crate::local_files::ScanReport>,
}

/// Rescans the local music folders in the background.
#[tauri::command]
#[specta::specta]
pub fn local_rescan(local: State<'_, std::sync::Arc<crate::local_files::LocalLibrary>>) {
    local.request_scan();
}

#[tauri::command]
#[specta::specta]
pub fn local_scan_status(
    local: State<'_, std::sync::Arc<crate::local_files::LocalLibrary>>,
) -> LocalScanStatus {
    LocalScanStatus {
        scanning: local.is_scanning(),
        last: local.last_report(),
    }
}

/// Creates a smart playlist.
#[tauri::command]
#[specta::specta]
pub async fn lib_smart_create(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    rules: sonora_library::smart::SmartRules,
) -> AppResult<String> {
    let id = write(&state, move |c| playlists::create_smart(c, &name, &rules)).await?;
    changed(&app, LibraryScope::Playlists, Some(&id));
    Ok(id)
}

/// Replaces the rules of a smart playlist.
#[tauri::command]
#[specta::specta]
pub async fn lib_smart_update(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    rules: sonora_library::smart::SmartRules,
) -> AppResult<()> {
    let pid = id.clone();
    write(&state, move |c| playlists::set_smart(c, &pid, &rules)).await?;
    changed(&app, LibraryScope::PlaylistItems, Some(&id));
    Ok(())
}

/// How many tracks the rules match right now (live preview in the editor).
#[tauri::command]
#[specta::specta]
pub async fn lib_smart_preview(
    state: State<'_, AppState>,
    rules: sonora_library::smart::SmartRules,
) -> AppResult<u32> {
    read(&state, move |c| {
        sonora_library::smart::summary(c, &rules).map(|(n, _)| n)
    })
    .await
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct ExactDuplicate {
    pub track: Track,
    /// Every repeat after the first occurrence (safe to remove).
    pub extra_item_ids: Vec<i64>,
}

#[derive(Debug, Clone, serde::Serialize, specta::Type)]
pub struct DuplicateReport {
    pub exact: Vec<ExactDuplicate>,
    /// Groups of items that are probably the same song (review one by one).
    pub probable: Vec<Vec<PlaylistItem>>,
}

/// Exact and probable duplicates of a playlist.
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_duplicates(
    state: State<'_, AppState>,
    id: String,
) -> AppResult<DuplicateReport> {
    let items = read(&state, move |c| {
        let mut all = Vec::new();
        loop {
            let page = playlists::items_range(c, &id, all.len() as u32, 1000)?;
            let done = page.len() < 1000;
            all.extend(page);
            if done || all.len() >= 20_000 {
                return Ok(all);
            }
        }
    })
    .await?;
    let mut first: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut exact: Vec<ExactDuplicate> = Vec::new();
    let mut unique: Vec<&PlaylistItem> = Vec::new();
    for item in &items {
        match first.get(item.track.video_id.as_str()) {
            Some(&i) => exact[i].extra_item_ids.push(item.item_id),
            None => {
                first.insert(&item.track.video_id, exact.len());
                exact.push(ExactDuplicate {
                    track: item.track.clone(),
                    extra_item_ids: Vec::new(),
                });
                unique.push(item);
            }
        }
    }
    exact.retain(|d| !d.extra_item_ids.is_empty());
    let keyed: Vec<(usize, &Track)> = unique
        .iter()
        .enumerate()
        .map(|(i, it)| (i, &it.track))
        .collect();
    let probable = sonora_sync::matcher::probable_duplicates(&keyed)
        .into_iter()
        .map(|g| g.into_iter().map(|i| unique[i].clone()).collect())
        .collect();
    Ok(DuplicateReport { exact, probable })
}

/// A new playlist with the union of several (no repeats). Returns its id.
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_merge(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<String>,
    name: String,
) -> AppResult<String> {
    if ids.len() < 2 {
        return Err(AppError::new(
            ErrorCode::InvalidInput,
            "pick at least two playlists",
        ));
    }
    let id = write(&state, move |c| playlists::merge(c, &ids, &name)).await?;
    changed(&app, LibraryScope::Playlists, Some(&id));
    Ok(id)
}

/// Exports a playlist (asks where to save). Returns the file, or `None` if cancelled.
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_export(
    app: AppHandle,
    id: String,
    format: crate::playlist_files::ExportFormat,
) -> AppResult<Option<String>> {
    crate::playlist_files::export_one(&app, &id, format)
        .await
        .map_err(AppError::internal)
}

/// Exports every playlist into one ZIP (asks where to save).
#[tauri::command]
#[specta::specta]
pub async fn lib_export_all(
    app: AppHandle,
    format: crate::playlist_files::ExportFormat,
) -> AppResult<Option<String>> {
    crate::playlist_files::export_all(&app, format)
        .await
        .map_err(AppError::internal)
}

/// Imports a playlist file (asks which). `None` if cancelled.
#[tauri::command]
#[specta::specta]
pub async fn lib_playlist_import(
    app: AppHandle,
) -> AppResult<Option<crate::playlist_files::ImportReport>> {
    let report = crate::playlist_files::import(&app)
        .await
        .map_err(|e| AppError::new(ErrorCode::InvalidInput, e))?;
    if let Some(r) = &report {
        changed(&app, LibraryScope::Playlists, Some(&r.playlist_id));
    }
    Ok(report)
}
