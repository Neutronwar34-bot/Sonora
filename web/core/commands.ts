// Command table of the web version: the same names as the Rust commands
// (src-tauri/src/commands), answered in the browser. What needs the desktop
// (downloads, local files, Spotify mirror, cloud, Discord, TV, Connect…)
// answers "not available on the web" or an empty state, so every view still
// opens.
import type { AppError, Settings, SettingsPatch, Track } from "../../src/ipc";
import { Channel } from "../shim/core";
import { emitBus } from "./bus";
import { installEmbed } from "./embed";
import * as lib from "./library";
import { getLyrics, setOffset } from "./lyrics";
import * as player from "./player";
import { data, ready, save } from "./store";
import * as ytm from "./ytm";

type Args = Record<string, unknown>;
type Handler = (a: Args) => unknown;

export const WEB_ONLY_DESKTOP = "Disponible en la app de escritorio de Sonora, no en la web.";

class CommandError {
  constructor(
    readonly code: AppError["code"],
    readonly message: string,
  ) {}
}

const unsupported = (): never => {
  throw new CommandError("not_ready", WEB_ONLY_DESKTOP);
};

// --- Settings ------------------------------------------------------------------

function applyLocale(s: Settings) {
  const nav = typeof navigator !== "undefined" ? navigator.language : "es-ES";
  const [lang, region] = nav.split("-");
  const appLang =
    s.appearance.language && s.appearance.language !== "system" ? s.appearance.language : null;
  ytm.setLocale(
    s.region.content_language ?? appLang ?? lang ?? "es",
    s.region.country ?? region?.toUpperCase() ?? "ES",
  );
}

async function settings(): Promise<Settings> {
  if (!data.settings) {
    data.settings = await ytm.defaultSettings();
    save("settings");
  }
  return data.settings;
}

async function settingsSet(patch: SettingsPatch): Promise<Settings> {
  const s = await settings();
  const sections: string[] = [];
  for (const [key, value] of Object.entries(patch)) {
    if (value === null || value === undefined) continue;
    (s as unknown as Record<string, unknown>)[key] = value;
    sections.push(key);
  }
  save("settings");
  applyLocale(s);
  player.actions.setRate(s.playback.speed || 1);
  emitBus("settings-changed", { settings: s, sections });
  return s;
}

// --- Table ---------------------------------------------------------------------

const t = (a: Args, k: string) => a[k] as Track;
const ts = (a: Args, k: string) => a[k] as Track[];
const str = (a: Args, k: string) => a[k] as string;
const num = (a: Args, k: string) => a[k] as number;

const handlers: Record<string, Handler> = {
  app_ready: () => null,
  last_crash: () => null,
  app_restart: () => location.reload(),
  update_default_url: () => "",
  update_check: () => null,
  settings_get: () => settings(),
  settings_set: (a) => settingsSet(a.patch as SettingsPatch),
  app_flag_get: (a) => data.flags[str(a, "key")] ?? null,
  app_flag_set: (a) => {
    data.flags[str(a, "key")] = str(a, "value");
    save("flags");
    return null;
  },

  // Catalog
  ytm_search: (a) => {
    if (!a.continuation) lib.searches.record(str(a, "query"));
    return ytm.search(str(a, "query"), a.filter as string | null, a.continuation as string | null);
  },
  ytm_search_boost: () => ({ top: null, songs: [] }),
  ytm_suggestions: (a) => ytm.suggestions(str(a, "query")),
  ytm_artist: (a) => ytm.artist(str(a, "id")),
  ytm_artist_albums: (a) => ytm.artistAlbums(a.link as never),
  ytm_album: (a) => ytm.album(str(a, "id")),
  ytm_playlist: (a) => ytm.playlist(str(a, "id")),
  ytm_playlist_continuation: (a) => ytm.playlistContinuation(str(a, "token")),
  ytm_watch_playlist: (a) =>
    ytm.watch(a.seed as never, a.radio as boolean, a.continuation as string | null),
  ytm_home: () => ytm.home(),
  ytm_charts: () => ytm.charts(),
  ytm_new_releases: () => ytm.newReleases(),
  ytm_mood_categories: () => ytm.moods(),
  ytm_mood_playlists: (a) => ytm.moodPlaylists(str(a, "params")),
  ytm_session_expired: () => false,
  ytm_sign_in_cookies: unsupported,
  ytm_sign_in_window: unsupported,
  ytm_sign_out: () => null,
  ytm_sync_library: unsupported,
  video_source: (a) => (t(a, "track").kind === "video" ? t(a, "track").video_id : null),
  share_links: (a) => {
    const id = t(a, "track").video_id;
    return {
      youtube_music: `https://music.youtube.com/watch?v=${id}`,
      spotify: null,
      apple_music: null,
      universal: `https://song.link/y/${id}`,
    };
  },
  search_history_list: (a) => lib.searches.list(str(a, "prefix"), num(a, "limit")),
  search_history_remove: (a) => lib.searches.remove(str(a, "query")) ?? null,
  search_history_clear: () => lib.searches.clear() ?? null,
  lyrics_get: (a) => getLyrics(t(a, "track")),
  lyrics_set_offset: (a) => setOffset(str(a, "trackId"), num(a, "offsetMs")) ?? null,

  // Player and queue
  player_play: (a) =>
    player.play(a.context as never, ts(a, "tracks"), num(a, "startIndex")) ?? null,
  player_toggle: () => player.actions.toggle(),
  player_pause: () => player.actions.pause(),
  player_resume: () => player.actions.resume(),
  player_next: () => player.actions.next(),
  player_previous: () => player.actions.previous(),
  player_seek: (a) => player.actions.seek(num(a, "ms")),
  player_set_volume: (a) => player.actions.setVolume(a.volume as number | null),
  player_set_muted: (a) => player.actions.setMuted(a.muted as boolean),
  player_set_shuffle: (a) => player.actions.setShuffle(a.shuffle as boolean),
  player_set_smart_shuffle: (a) => player.actions.setSmartShuffle(a.on as boolean),
  player_set_repeat: (a) => player.actions.setRepeat(a.mode as never),
  player_set_sleep_timer: (a) =>
    player.actions.setSleepTimer(a.minutes as number | null, a.endOfTrack as boolean),
  player_state: () => player.stateView(),
  player_subscribe_position: (a) => player.subscribePosition(a.channel as never),
  player_subscribe_levels: () => undefined,
  player_unsubscribe_levels: () => undefined,
  queue_get: (a) => player.queueView(num(a, "offset"), num(a, "limit")),
  queue_play_next: (a) => player.queue.playNext(ts(a, "tracks")) ?? null,
  queue_add: (a) => player.queue.add(ts(a, "tracks")) ?? null,
  queue_remove: (a) => player.queue.remove(a.entryIds as number[]),
  queue_move: (a) => player.queue.move(num(a, "entryId"), num(a, "index")),
  queue_clear: () => player.queue.clear(),

  // Library
  lib_search: (a) => lib.search(str(a, "query"), num(a, "limit")),
  lib_liked_ids: () => lib.likedIds(),
  lib_set_liked: (a) => {
    lib.setLiked([t(a, "track")], a.liked as boolean);
    return null;
  },
  lib_set_liked_many: (a) => lib.setLiked(ts(a, "tracks"), a.liked as boolean),
  lib_tracks_count: (a) => lib.tracksCount(a.filter as never),
  lib_tracks_range: (a) =>
    lib.tracksRange(a.filter as never, a.sort as never, num(a, "offset"), num(a, "limit")),
  lib_recent_plays: (a) => lib.recentPlays(num(a, "offset"), num(a, "limit")),
  lib_recent_playlists: (a) => lib.recentPlaylists(num(a, "limit")),
  lib_recent_contexts: (a) => lib.recentContexts(num(a, "limit")),
  lib_playlists_containing: (a) => lib.playlist.containing(a.trackIds as string[]),
  lib_duplicate_playlists: () => [],
  lib_merge_duplicates: () => 0,
  lib_hidden: () => lib.hidden(),
  lib_hide_track: (a) => lib.hideTrack(t(a, "track"), a.hide as boolean),
  lib_hide_artist: (a) => lib.hideArtist(str(a, "name"), a.hide as boolean),
  lib_set_hide_explicit: (a) => lib.setHideExplicit(a.on as boolean),
  lib_album_set_saved: (a) => {
    lib.albums.set(a.album as never, a.saved as boolean);
    return null;
  },
  lib_album_is_saved: (a) => lib.albums.isSaved(str(a, "id")),
  lib_saved_albums: () => lib.albums.list(),
  lib_artist_set_followed: (a) => {
    lib.artists.set(a.artist as never, a.followed as boolean);
    return null;
  },
  lib_artist_is_followed: (a) => lib.artists.isFollowed(str(a, "id")),
  lib_followed_artists: () => lib.artists.list(),
  lib_playlists: () => lib.playlists(),
  lib_playlist_get: (a) => lib.playlistGet(str(a, "id")),
  lib_playlist_create: (a) =>
    lib.playlistCreate(str(a, "name"), a.description as string | null, ts(a, "tracks")),
  lib_playlist_update: (a) =>
    lib.playlist.update(str(a, "id"), a.name as string | null, a.description as string | null) ??
    null,
  lib_playlist_set_cover: unsupported,
  lib_playlist_set_pinned: (a) => lib.playlist.setPinned(str(a, "id"), a.pinned as boolean) ?? null,
  lib_playlist_delete: (a) => lib.playlist.delete(str(a, "id")) ?? null,
  lib_playlist_duplicate: (a) => lib.playlist.duplicate(str(a, "id"), str(a, "name")),
  lib_playlist_move: (a) =>
    lib.playlist.move(str(a, "id"), a.prev as string | null, a.next as string | null) ?? null,
  lib_playlist_items: (a) => lib.playlist.items(str(a, "id"), num(a, "offset"), num(a, "limit")),
  lib_playlist_add: (a) =>
    lib.playlist.add(str(a, "id"), ts(a, "tracks"), a.index as number | null),
  lib_playlist_remove: (a) => lib.playlist.remove(str(a, "id"), a.itemIds as number[]) ?? null,
  lib_playlist_move_item: (a) =>
    lib.playlist.moveItem(
      str(a, "id"),
      num(a, "itemId"),
      a.prev as number | null,
      a.next as number | null,
    ) ?? null,
  lib_playlist_import_remote: (a) =>
    lib.playlist.importRemote(
      str(a, "remoteId"),
      str(a, "name"),
      a.description as string | null,
      ts(a, "tracks"),
    ),
  lib_playlist_find_remote: (a) => lib.playlist.findRemote(str(a, "remoteId")),
  lib_playlist_merge: (a) => lib.playlist.merge(a.ids as string[], str(a, "name")),
  lib_playlist_set_folder: (a) =>
    lib.playlist.setFolder(str(a, "id"), a.folder as string | null) ?? null,
  lib_playlist_set_keep_downloaded: () => 0,
  lib_playlist_duplicates: () => ({ groups: [] }),
  lib_playlist_upload: unsupported,
  lib_copy_likes: () => 0,
  lib_folders: () => lib.folders.list(),
  lib_folder_create: (a) => lib.folders.create(str(a, "name"), a.parent as string | null),
  lib_folder_rename: (a) => lib.folders.rename(str(a, "id"), str(a, "name")) ?? null,
  lib_folder_delete: (a) => lib.folders.delete(str(a, "id")) ?? null,
  lib_smart_create: unsupported,
  lib_smart_update: unsupported,
  lib_smart_preview: () => 0,
  lib_playlist_export: unsupported,
  lib_export_all: unsupported,
  lib_playlist_import: unsupported,

  // Discovery (built from the desktop's history and other platforms)
  discovery_mixes: () => [],
  discovery_new_releases: () => [],
  discovery_refresh_weekly: () => 0,
  playlist_recommendations: () => [],
  taste_genres: () => [],
  taste_for_you: () => [],
  spotify_home: () => [],
  dj_request: unsupported,
  dj_speak: unsupported,
  dj_voice_prepare: () => null,
  dj_voice_clip: unsupported,
  stats_summary: unsupported,

  // Desktop-only services: empty states.
  tools_status: () => ({ yt_dlp: { installed: false, version: null, checked_at: null } }),
  tools_update: unsupported,
  diagnostics: () => ({
    version: "web",
    startup_ms: null,
    routes: [],
    tools: { yt_dlp: { installed: false, version: null, checked_at: null } },
  }),
  enrich_tracks: () => 0,
  enrich_status: () => ({
    running: false,
    total: 0,
    done: 0,
    found: 0,
    not_found: 0,
    failed: 0,
    stopped: null,
  }),
  dl_enqueue: unsupported,
  dl_list: () => [],
  dl_pause: () => null,
  dl_resume: () => null,
  dl_cancel: () => null,
  dl_clear_finished: () => null,
  dl_remove: () => null,
  dl_downloaded_ids: () => [],
  dl_folder: () => null,
  dl_ffmpeg_status: () => ({ available: false, can_install: false, download_mb: 0 }),
  dl_ffmpeg_install: unsupported,
  local_rescan: () => undefined,
  local_scan_status: () => ({ scanning: false, last: null }),
  audio_output_devices: () => [],
  cache_usage: () => ({
    audio_bytes: 0,
    image_bytes: 0,
    download_bytes: 0,
    download_files: 0,
    database_bytes: 0,
    log_bytes: 0,
    other_bytes: 0,
  }),
  cache_clear: () => null,
  mini_player_toggle: unsupported,
  open_downloads_folder: unsupported,
  pick_folder: () => null,
  save_png: unsupported,
  backup_create: unsupported,
  backup_restore: unsupported,
  cloud_status: () => ({ signed_in: false, email: null, profile: null }),
  friends_list: () => [],
  shared_playlists: () => [],
  jam_list: () => [],
  connect_info: () => ({ device_id: "web", name: "Navegador", kind: "web", devices: [] }),
  connect_set_name: () => null,
  tv_screens: () => [],
  discord_status: () => "off",
  scrobble_status: () => ({
    lastfm: { user: null, pending: 0 },
    listenbrainz: { user: null, pending: 0 },
  }),
  sync_providers: () => [],
  sync_jobs: () => [],
  mirror_status: () => ({
    running: false,
    last_run: null,
    pushed: 0,
    pulled: 0,
    unmatched: 0,
    pending: 0,
    error: null,
    match_done: 0,
    match_total: 0,
    likes_only: false,
  }),
  mirror_unmatched_likes: () => [],
};

let booted: Promise<void> | null = null;
function boot(): Promise<void> {
  booted ??= (async () => {
    await ready();
    const s = await settings();
    applyLocale(s);
    player.restore();
    installEmbed();
  })();
  return booted;
}

/** Tauri passes arguments as JSON: copy them so the core never holds UI proxies. */
function plain(args: Args): Args {
  const out: Args = {};
  for (const [k, v] of Object.entries(args)) {
    out[k] = v instanceof Channel || v === undefined ? v : JSON.parse(JSON.stringify(v));
  }
  return out;
}

export async function dispatch(cmd: string, args: Args): Promise<unknown> {
  await boot();
  const handler = handlers[cmd];
  try {
    if (!handler) unsupported();
    const value = await (handler as Handler)(plain(args));
    return value === undefined ? null : value;
  } catch (e) {
    const err: AppError =
      e instanceof CommandError
        ? { code: e.code, message: e.message }
        : e instanceof lib.LibError
          ? { code: e.code, message: e.message }
          : e instanceof ytm.YtmError
            ? { code: e.code, message: e.message }
            : { code: "internal", message: e instanceof Error ? e.message : String(e) };
    // Rejecting with a plain object is how Tauri reports a command's Err.
    throw err;
  }
}
