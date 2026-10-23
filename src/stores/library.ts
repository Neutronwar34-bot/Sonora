// Library state shared by every view: liked ids (for hearts), the playlist
// list (sidebar), saved albums and followed artists. Refreshed on
// `library-changed`, so every write shows up everywhere at once.
import { createSignal } from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import { t } from "../i18n";
import {
  type AlbumSummary,
  type ArtistSummary,
  events,
  ipc,
  type LibraryChanged,
  type PlaylistFolder,
  type PlaylistInfo,
  type Track,
} from "../ipc";
import { showStamp } from "./stamp";
import { showToast } from "./ui";

const [likedIds, setLikedIds] = createSignal<ReadonlySet<string>>(new Set());
const [library, setLibrary] = createStore<{
  playlists: PlaylistInfo[];
  folders: PlaylistFolder[];
  albums: AlbumSummary[];
  artists: ArtistSummary[];
}>({ playlists: [], folders: [], albums: [], artists: [] });

export { library, likedIds };

/** True once the first load of the library finished (the start screen waits). */
const [libraryReady, setLibraryReady] = createSignal(false);
/** Parts of the library loaded so far (likes, playlists, albums, artists),
 *  for the start screen's percentage. */
const [libraryParts, setLibraryParts] = createSignal(0);
export const LIBRARY_PARTS = 4;
export { libraryParts, libraryReady };

export const isLiked = (id: string) => likedIds().has(id);

type Listener = (e: LibraryChanged) => void;
const listeners = new Set<Listener>();

/** Runs `fn` on every library change (views use it to reload their rows). */
export function onLibraryChanged(fn: Listener): () => void {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

const reload = {
  likes: async () => setLikedIds(new Set(await ipc.libLikedIds())),
  playlists: async () => {
    const [lists, folders] = await Promise.all([ipc.libPlaylists(), ipc.libFolders()]);
    setLibrary("playlists", reconcile(lists));
    setLibrary("folders", reconcile(folders));
  },
  albums: async () => setLibrary("albums", reconcile(await ipc.libSavedAlbums())),
  artists: async () => setLibrary("artists", reconcile(await ipc.libFollowedArtists())),
};

let started = false;

/** Subscribes to library events and loads everything. Safe to call twice. */
export async function loadLibrary(): Promise<void> {
  if (started) return;
  started = true;
  await events.libraryChanged.listen((e) => {
    const scope = e.payload.scope;
    if (scope === "likes") void reload.likes();
    // Item changes alter counts and thumbnails in the sidebar too.
    if (scope === "playlists" || scope === "playlist_items") void reload.playlists();
    if (scope === "albums") void reload.albums();
    if (scope === "artists") void reload.artists();
    for (const fn of listeners) fn(e.payload);
  });
  await Promise.all(
    Object.values(reload).map((f) =>
      f()
        .catch(console.error)
        .finally(() => setLibraryParts((n) => n + 1)),
    ),
  );
  setLibraryReady(true);
}

/** Likes/unlikes with an optimistic update (the heart flips immediately). */
export async function setLiked(track: Track, liked: boolean) {
  const id = track.video_id;
  const prev = likedIds();
  const next = new Set(prev);
  if (liked) next.add(id);
  else next.delete(id);
  setLikedIds(next);
  if (liked) showStamp(id, "saved");
  try {
    await ipc.libSetLiked(track, liked);
  } catch (e) {
    setLikedIds(prev);
    showToast(t("errors.saveFailed"), "error");
    console.error(e);
  }
}

export const toggleLiked = (track: Track) => setLiked(track, !isLiked(track.video_id));

/** Likes or unlikes many tracks: one optimistic update, 500 per IPC call. */
export async function setLikedMany(tracks: Track[], liked: boolean) {
  if (tracks.length === 1 && tracks[0]) return setLiked(tracks[0], liked);
  const prev = likedIds();
  const next = new Set(prev);
  for (const x of tracks) {
    if (liked) next.add(x.video_id);
    else next.delete(x.video_id);
  }
  setLikedIds(next);
  try {
    for (let i = 0; i < tracks.length; i += 500) {
      await ipc.libSetLikedMany(tracks.slice(i, i + 500), liked);
    }
    showToast(
      t(liked ? "liked.addedMany" : "liked.removedMany", { count: tracks.length }),
      "success",
    );
  } catch (e) {
    setLikedIds(prev);
    showToast(t("errors.saveFailed"), "error");
    console.error(e);
  }
}

export async function createPlaylist(name: string, tracks: Track[] = []) {
  const info = await ipc.libPlaylistCreate(name, null, tracks.slice(0, 500));
  // Show it at once; the event reload follows.
  setLibrary("playlists", (list) => [...list, info]);
  return info;
}

export async function addToPlaylist(playlist: PlaylistInfo, tracks: Track[], index?: number) {
  try {
    const n = await ipc.libPlaylistAdd(playlist.id, tracks.slice(0, 500), index ?? null);
    showToast(t("playlist.added", { count: n, name: playlist.name }), "success");
  } catch (e) {
    showToast(t("errors.saveFailed"), "error");
    console.error(e);
  }
}

/** Local playlist ids are UUIDs; remote YouTube Music ids never are. */
export const isLocalPlaylistId = (id: string) =>
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(id);
