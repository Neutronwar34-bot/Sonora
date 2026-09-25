// Headless track actions shared by every view and theme (play, queue, menus).
import { t } from "../i18n";
import { ipc, type PlayContext, type Track, type WatchSeed } from "../ipc";
import { type MenuItem, openContextMenu, showToast } from "../stores/ui";

/** Tracks per IPC call (the backend rejects more than 500). */
const CHUNK = 500;

/** Plays `tracks` as a context starting at `index`. */
export async function playTracks(context: PlayContext, tracks: Track[], index: number) {
  try {
    // Large lists: send a window around the start so the call stays small.
    if (tracks.length > CHUNK) {
      const from = Math.max(0, Math.min(index, tracks.length - CHUNK));
      await ipc.playerPlay(context, tracks.slice(from, from + CHUNK), index - from);
    } else {
      await ipc.playerPlay(context, tracks, index);
    }
  } catch (e) {
    showToast(t("errors.playFailed"), "error");
    console.error(e);
  }
}

/** "Play" button of a page: the whole list from the start, in order. */
export async function playInOrder(context: PlayContext, tracks: Track[]) {
  if (tracks.length === 0) return;
  await ipc.playerSetShuffle(false);
  await playTracks(context, tracks, 0);
}

/** Plays `tracks` in random order, starting from a random one. */
export async function playShuffled(context: PlayContext, tracks: Track[]) {
  if (tracks.length === 0) return;
  await ipc.playerSetShuffle(true);
  await playTracks(context, tracks, Math.floor(Math.random() * tracks.length));
}

/** Starts a radio from `seed` (a track, album or artist mix). */
export async function startRadio(seed: WatchSeed, name: string) {
  try {
    const radio = await ipc.ytmWatchPlaylist(seed, true);
    if (radio.tracks.length === 0) throw new Error("empty radio");
    await ipc.playerSetShuffle(false);
    await playTracks({ kind: "radio", seed: t("radio.of", { name }) }, radio.tracks, 0);
  } catch (e) {
    showToast(t("errors.radioFailed"), "error");
    console.error(e);
  }
}

/** Plays a whole album from a card, without opening it. */
export async function playAlbum(id: string) {
  try {
    const album = await ipc.ytmAlbum(id);
    await playInOrder({ kind: "album", id, title: album.title }, album.tracks);
  } catch (e) {
    showToast(t("errors.playFailed"), "error");
    console.error(e);
  }
}

/** Plays a remote playlist from a card (first page). */
export async function playPlaylist(id: string) {
  try {
    const list = await ipc.ytmPlaylist(id);
    await playInOrder({ kind: "playlist", id, name: list.title }, list.tracks);
  } catch (e) {
    showToast(t("errors.playFailed"), "error");
    console.error(e);
  }
}

export async function playNext(tracks: Track[]) {
  await ipc.queuePlayNext(tracks.slice(0, CHUNK));
  showToast(t("queue.addedNext", { count: tracks.length }), "success");
}

export async function addToQueue(tracks: Track[]) {
  await ipc.queueAdd(tracks.slice(0, CHUNK));
  showToast(t("queue.added", { count: tracks.length }), "success");
}

export function trackLink(track: Track): string {
  return `https://music.youtube.com/watch?v=${track.video_id}`;
}

export interface MenuContext {
  navigate: (href: string) => void;
  /** Extra items from the calling view (e.g. "remove from this playlist"). */
  extra?: MenuItem[];
}

/** Context menu for one or more tracks (selection-aware). */
export function openTrackMenu(e: MouseEvent, tracks: Track[], ctx: MenuContext) {
  const first = tracks[0];
  if (!first) return;
  const single = tracks.length === 1;
  const artist = first.artists.find((a) => a.id);
  const items: MenuItem[] = [
    { id: "play-next", label: t("menu.playNext"), run: () => void playNext(tracks) },
    { id: "add-queue", label: t("menu.addToQueue"), run: () => void addToQueue(tracks) },
    {
      id: "start-radio",
      label: t("menu.startRadio"),
      disabled: !single,
      run: () =>
        void startRadio({ video_id: first.video_id, playlist_id: null, params: null }, first.title),
    },
    {
      id: "go-artist",
      label: t("menu.goToArtist"),
      disabled: !single || !artist,
      run: () => artist?.id && ctx.navigate(`/artist/${artist.id}`),
    },
    {
      id: "go-album",
      label: t("menu.goToAlbum"),
      disabled: !single || !first.album?.id,
      run: () => first.album?.id && ctx.navigate(`/album/${first.album.id}`),
    },
    {
      id: "copy-link",
      label: t("menu.copyLink"),
      disabled: !single,
      run: () => {
        void navigator.clipboard?.writeText(trackLink(first));
        showToast(t("menu.linkCopied"), "success");
      },
    },
    ...(ctx.extra ?? []),
  ];
  openContextMenu(e, items);
}

/** MIME type used when dragging tracks (payload: JSON `Track[]`). */
export const TRACKS_MIME = "application/x-sonora-tracks";

export function readDraggedTracks(e: DragEvent): Track[] | null {
  const raw = e.dataTransfer?.getData(TRACKS_MIME);
  if (!raw) return null;
  try {
    return JSON.parse(raw) as Track[];
  } catch {
    return null;
  }
}
