//! Typed IPC contract: every command and event registered here is exported to
//! `src/ipc/bindings.ts` (see `docs/specs/ipc-contract.md`).

use std::path::Path;

use tauri_specta::{Builder, collect_commands, collect_events};

use crate::commands::{
    app, catalog, cloud, discovery, downloads, library, lyrics, player, scrobble, settings, sync,
    system, tools, tv, update,
};
use crate::connect::ConnectDevicesChanged;
use crate::crash;
use crate::enrich::EnrichChanged;
use crate::events::{DownloadsChanged, DownloadsProgress, LibraryChanged, SettingsChanged};
use crate::mirror::MirrorChanged;
use crate::player::{PlayerStateChanged, QueueChanged, SegmentSkipped};
use crate::sync_jobs::SyncJobChanged;

/// Bindings file, relative to the `src-tauri` crate root.
pub const BINDINGS_PATH: &str = "../src/ipc/bindings.ts";

pub fn builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            app::app_ready,
            settings::settings_get,
            settings::settings_set,
            catalog::ytm_search,
            catalog::ytm_search_boost,
            catalog::ytm_suggestions,
            catalog::video_source,
            catalog::share_links,
            catalog::ytm_artist,
            catalog::ytm_artist_albums,
            catalog::ytm_album,
            catalog::ytm_playlist,
            catalog::ytm_playlist_continuation,
            catalog::ytm_watch_playlist,
            tools::tools_status,
            tools::tools_update,
            tools::diagnostics,
            player::player_play,
            player::player_toggle,
            player::player_pause,
            player::player_resume,
            player::player_next,
            player::player_previous,
            player::player_seek,
            player::player_set_volume,
            player::player_set_muted,
            player::player_set_shuffle,
            player::player_set_smart_shuffle,
            player::player_set_repeat,
            player::player_state,
            player::player_set_sleep_timer,
            player::player_subscribe_position,
            player::player_subscribe_levels,
            player::player_unsubscribe_levels,
            player::queue_get,
            player::queue_play_next,
            player::queue_add,
            player::queue_remove,
            player::queue_move,
            player::queue_clear,
            library::lib_search,
            library::lib_liked_ids,
            library::lib_set_liked,
            library::lib_set_liked_many,
            library::lib_tracks_count,
            library::lib_tracks_range,
            library::lib_recent_plays,
            library::lib_recent_playlists,
            library::lib_recent_contexts,
            library::lib_playlists_containing,
            library::lib_duplicate_playlists,
            library::lib_merge_duplicates,
            library::lib_hidden,
            library::lib_hide_track,
            library::lib_hide_artist,
            library::lib_set_hide_explicit,
            library::stats_summary,
            system::save_png,
            system::backup_create,
            system::backup_restore,
            system::app_restart,
            cloud::cloud_status,
            cloud::cloud_sign_up,
            cloud::cloud_sign_in,
            cloud::cloud_sign_out,
            cloud::cloud_set_name,
            cloud::cloud_sync_now,
            cloud::friends_list,
            cloud::friends_add,
            cloud::friends_accept,
            cloud::friends_remove,
            cloud::shared_playlists,
            cloud::shared_playlist_save,
            cloud::playlist_share,
            cloud::blend_make,
            cloud::jam_list,
            cloud::jam_start,
            cloud::jam_join,
            cloud::jam_leave,
            cloud::connect_info,
            cloud::connect_command,
            cloud::connect_transfer_here,
            cloud::connect_transfer_to,
            cloud::connect_set_name,
            crash::last_crash,
            update::update_check,
            update::update_default_url,
            update::update_install,
            tv::tv_screens,
            tv::tv_pair,
            tv::tv_forget,
            tv::tv_play,
            tv::tv_control,
            library::lib_album_set_saved,
            library::lib_album_is_saved,
            library::lib_saved_albums,
            library::lib_artist_set_followed,
            library::lib_artist_is_followed,
            library::lib_followed_artists,
            library::lib_playlists,
            library::lib_playlist_get,
            library::lib_playlist_create,
            library::lib_playlist_upload,
            library::lib_copy_likes,
            library::lib_playlist_update,
            library::lib_playlist_set_cover,
            library::lib_playlist_set_pinned,
            library::lib_playlist_delete,
            library::lib_playlist_duplicate,
            library::lib_playlist_move,
            library::lib_playlist_items,
            library::lib_playlist_add,
            library::lib_playlist_remove,
            library::lib_playlist_move_item,
            library::lib_playlist_import_remote,
            library::lib_playlist_find_remote,
            downloads::dl_enqueue,
            downloads::enrich_tracks,
            downloads::enrich_status,
            downloads::dl_ffmpeg_status,
            downloads::dl_ffmpeg_install,
            downloads::dl_list,
            downloads::dl_pause,
            downloads::dl_resume,
            downloads::dl_cancel,
            downloads::dl_clear_finished,
            downloads::dl_remove,
            downloads::dl_downloaded_ids,
            downloads::dl_folder,
            downloads::lib_playlist_set_keep_downloaded,
            system::audio_output_devices,
            system::cache_usage,
            system::cache_clear,
            app::mini_player_toggle,
            system::open_downloads_folder,
            system::pick_folder,
            system::app_flag_get,
            system::app_flag_set,
            catalog::ytm_home,
            catalog::ytm_sign_in_cookies,
            catalog::ytm_sign_in_window,
            catalog::ytm_session_expired,
            catalog::ytm_sign_out,
            catalog::spotify_sign_in,
            catalog::spotify_web_sign_in,
            catalog::spotify_sign_out,
            catalog::youtube_api_sign_in,
            catalog::youtube_api_sign_out,
            catalog::ytm_sync_library,
            library::search_history_list,
            library::lib_folders,
            library::lib_playlist_export,
            library::lib_export_all,
            library::lib_playlist_import,
            library::lib_playlist_duplicates,
            library::lib_playlist_merge,
            library::lib_smart_create,
            library::lib_smart_update,
            library::lib_smart_preview,
            library::local_rescan,
            library::local_scan_status,
            library::lib_folder_create,
            library::lib_folder_rename,
            library::lib_folder_delete,
            library::lib_playlist_set_folder,
            library::search_history_remove,
            library::search_history_clear,
            catalog::ytm_charts,
            catalog::ytm_new_releases,
            catalog::ytm_mood_categories,
            catalog::ytm_mood_playlists,
            discovery::discovery_mixes,
            discovery::discovery_new_releases,
            discovery::playlist_recommendations,
            discovery::discovery_refresh_weekly,
            discovery::taste_genres,
            discovery::taste_for_you,
            discovery::dj_request,
            discovery::dj_speak,
            discovery::dj_voice_prepare,
            discovery::dj_voice_clip,
            discovery::spotify_home,
            lyrics::lyrics_get,
            lyrics::lyrics_set_offset,
            scrobble::scrobble_status,
            scrobble::scrobble_lastfm_begin,
            scrobble::scrobble_lastfm_finish,
            scrobble::scrobble_listenbrainz_connect,
            scrobble::scrobble_disconnect,
            scrobble::discord_status,
            sync::sync_providers,
            sync::sync_remote_playlists,
            sync::sync_start,
            sync::sync_jobs,
            sync::sync_job_items,
            sync::sync_choose,
            sync::sync_search,
            sync::sync_resume,
            sync::sync_cancel,
            sync::sync_save_report,
            sync::mirror_status,
            sync::mirror_run_now,
            sync::mirror_sync_likes,
            sync::mirror_import_likes,
            sync::mirror_restore_likes,
            sync::mirror_unmatched_likes,
            sync::mirror_search_like,
            sync::mirror_choose_like
        ])
        .events(collect_events![
            SettingsChanged,
            PlayerStateChanged,
            QueueChanged,
            SegmentSkipped,
            LibraryChanged,
            DownloadsChanged,
            DownloadsProgress,
            SyncJobChanged,
            EnrichChanged,
            MirrorChanged,
            ConnectDevicesChanged,
            crate::events::ReleaseAnnounced,
            crate::mirror::LikesImportProgress
        ])
        // Millisecond timestamps and durations fit in f64 without precision loss (< 2^53).
        .dangerously_cast_bigints_to_number()
}

fn typescript() -> specta_typescript::Typescript {
    specta_typescript::Typescript::default().header("// Generated by tauri-specta. Do not edit.")
}

/// Renders the bindings into `path`.
pub fn export(builder: &Builder<tauri::Wry>, path: &Path) -> Result<(), String> {
    builder
        .export(typescript(), path)
        .map_err(|e| e.to_string())
}

/// In debug builds, refreshes the bindings file only when its content changed,
/// so Vite doesn't reload on every start.
#[cfg(debug_assertions)]
pub fn export_if_changed(builder: &Builder<tauri::Wry>) {
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join(BINDINGS_PATH);
    let tmp = std::env::temp_dir().join("sonora-bindings.ts");
    if let Err(e) = export(builder, &tmp) {
        tracing::error!("cannot export IPC bindings: {e}");
        return;
    }
    let fresh = std::fs::read_to_string(&tmp).unwrap_or_default();
    let current = std::fs::read_to_string(&target).unwrap_or_default();
    if normalize(&fresh) != normalize(&current)
        && let Err(e) = std::fs::write(&target, fresh)
    {
        tracing::error!("cannot write IPC bindings: {e}");
    }
}

#[cfg(any(debug_assertions, test))]
fn normalize(s: &str) -> String {
    s.replace("\r\n", "\n").trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fails when Rust types changed but `src/ipc/bindings.ts` wasn't regenerated.
    /// Regenerate with `SONORA_UPDATE_BINDINGS=1 cargo test -p sonora bindings`.
    #[test]
    fn bindings_are_up_to_date() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path().join("bindings.ts");
        export(&builder(), &tmp).unwrap();
        let fresh = std::fs::read_to_string(&tmp).unwrap();
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join(BINDINGS_PATH);
        if std::env::var_os("SONORA_UPDATE_BINDINGS").is_some() {
            std::fs::write(&target, &fresh).unwrap();
            return;
        }
        let current = std::fs::read_to_string(&target).unwrap_or_default();
        assert!(
            normalize(&fresh) == normalize(&current),
            "src/ipc/bindings.ts is stale; run SONORA_UPDATE_BINDINGS=1 cargo test -p sonora bindings"
        );
    }
}
