// Headless track actions shared by every view and theme (play, queue, menus).

import { openCredits } from "../components/CreditsDialog";
import { pickPlaylistFor } from "../components/PlaylistPicker";
import { openShare } from "../components/ShareDialog";
import { t } from "../i18n";
import { type Candidate, ipc, type PlayContext, type Track, type WatchSeed } from "../ipc";
import { downloadTracks, isDownloaded, removeDownloads } from "../stores/downloads";
import { canEnrich, enrichTracks } from "../stores/enrich";
import { hideArtist, hideTrack, isArtistHidden, isTrackHidden } from "../stores/hidden";
import { isLiked, library, setLikedMany } from "../stores/library";
import { player } from "../stores/player";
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

/** Longest wait for the radio before playing the song on its own. */
const RADIO_WAIT_MS = 1500;

/**
 * A searched song, then its radio (like YouTube Music and Spotify): the
 * rest of the search results are other versions or unrelated songs. If the
 * radio is slow the song starts alone and autoplay continues after it.
 */
export async function playWithRadio(track: Track) {
  const seed = { video_id: track.video_id, playlist_id: null, params: null };
  const radio = ipc.ytmWatchPlaylist(seed, true).catch(() => null);
  const timeout = new Promise<null>((r) => setTimeout(() => r(null), RADIO_WAIT_MS));
  const found = await Promise.race([radio, timeout]);
  const rest = (found?.tracks ?? []).filter((x) => x.video_id !== track.video_id);
  try {
    await ipc.playerSetShuffle(false);
    await playTracks(
      { kind: "radio", seed: t("radio.of", { name: track.title }) },
      [track, ...rest],
      0,
    );
  } catch (e) {
    showToast(t("errors.playFailed"), "error");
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

/** Second-level menu: pick a playlist (or create one) for `tracks`. */
/** "Añadir a playlist": the searchable, scrollable picker (where the menu
 *  was opened doesn't matter any more; kept for the callers). */
export function openPlaylistPicker(_at: { clientX: number; clientY: number }, tracks: Track[]) {
  pickPlaylistFor(tracks);
}

/** How long a preview plays (from a third into the song, past the intro). */
const PREVIEW_MS = 20_000;
let previewTimer: ReturnType<typeof setTimeout> | undefined;

/** Plays a fragment of a song to decide on it (reviews of songs without a
 *  match): from about a third in, for 20 seconds, then pauses. */
export async function previewTrack(track: Track) {
  clearTimeout(previewTimer);
  await playTracks({ kind: "tracks" }, [track], 0);
  const at = Math.min(60_000, Math.round((track.duration_ms ?? 120_000) / 3));
  const started = Date.now();
  const wait = setInterval(() => {
    const st = player.value;
    const here = st?.current?.track.video_id === track.video_id;
    if (here && st?.status === "playing") {
      clearInterval(wait);
      void ipc.playerSeek(at);
      previewTimer = setTimeout(() => {
        if (player.value?.current?.track.video_id === track.video_id) void ipc.playerPause();
      }, PREVIEW_MS);
    } else if (Date.now() - started > 15_000) {
      clearInterval(wait);
    }
  }, 250);
}

/** A playable song for a review candidate: its full track, or one built from
 *  a YouTube video id (Spotify candidates can't be played here). */
export function candidateTrack(c: Candidate): Track | null {
  if (c.track) return c.track;
  if (!/^[\w-]{11}$/.test(c.id)) return null;
  return {
    video_id: c.id,
    title: c.title,
    artists: c.artists.map((name) => ({ id: null, name })),
    album: c.album ? { id: null, title: c.album } : null,
    duration_ms: c.duration_ms,
    thumbnail: c.thumbnail ? { url: c.thumbnail, width: 0, height: 0 } : null,
    explicit: false,
    kind: c.video ? "video" : "song",
    year: null,
  };
}

/** "Mi playlist n.º 3": the first number not taken yet. */
export function defaultPlaylistName(): string {
  const taken = new Set(library.playlists.map((p) => p.name));
  for (let n = library.playlists.length + 1; ; n++) {
    const name = t("playlist.defaultName", { n });
    if (!taken.has(name)) return name;
  }
}

/** Context menu for one or more tracks (selection-aware). */
export function openTrackMenu(e: MouseEvent, tracks: Track[], ctx: MenuContext) {
  const first = tracks[0];
  if (!first) return;
  const single = tracks.length === 1;
  const artist = first.artists.find((a) => a.id);
  const allLiked = tracks.every((x) => isLiked(x.video_id));
  const at = { clientX: e.clientX, clientY: e.clientY };
  const items: MenuItem[] = [
    { id: "play-next", label: t("menu.playNext"), run: () => void playNext(tracks) },
    { id: "add-queue", label: t("menu.addToQueue"), run: () => void addToQueue(tracks) },
    {
      id: "add-playlist",
      label: t("menu.addToPlaylist"),
      // After this menu closes, open the picker where it was.
      run: () => queueMicrotask(() => openPlaylistPicker(at, tracks)),
    },
    {
      id: "like",
      label: t(allLiked ? "menu.unlike" : "menu.like"),
      run: () => void setLikedMany(tracks, !allLiked),
    },
    tracks.every((x) => isDownloaded(x.video_id))
      ? {
          id: "remove-download",
          label: t("menu.removeDownload"),
          run: () => void removeDownloads(tracks),
        }
      : { id: "download", label: t("menu.download"), run: () => void downloadTracks(tracks) },
    ...(tracks.every((x) => canEnrich(x, isDownloaded(x.video_id)))
      ? [
          {
            id: "enrich",
            label: t("menu.enrich"),
            run: () => void enrichTracks(tracks.map((x) => x.video_id)),
          },
        ]
      : []),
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
      id: "share",
      label: t("menu.share"),
      disabled: !single || first.kind === "local",
      run: () => openShare(first),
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
    {
      id: "credits",
      label: t("credits.title"),
      disabled: !single,
      run: () => openCredits(first),
    },
    // Like Spotify's "Hide song" and "Don't play this artist".
    {
      id: "hide-track",
      label: t(single && isTrackHidden(first.video_id) ? "hidden.showTrack" : "hidden.hideTrack"),
      disabled: !single,
      run: () => void hideTrack(first, !isTrackHidden(first.video_id)),
    },
    ...(single && first.artists[0]
      ? [
          {
            id: "hide-artist",
            label: t(
              isArtistHidden(first.artists[0].name) ? "hidden.allowArtist" : "hidden.hideArtist",
              { name: first.artists[0].name },
            ),
            run: () => {
              const name = first.artists[0]?.name ?? "";
              void hideArtist(name, !isArtistHidden(name));
            },
          },
        ]
      : []),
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

/**
 * Plays a list loaded by ranges starting at `index`: fetches a window of up to
 * 500 rows around it (the queue takes at most that per call). `mode`: "row"
 * keeps the shuffle setting (double-click), "ordered" is the Play button and
 * "shuffle" the Shuffle button.
 */
export async function playFromSlice(
  context: PlayContext,
  slice: (from: number, to: number) => Promise<Track[]>,
  count: number,
  index: number,
  mode: "row" | "ordered" | "shuffle" = "row",
) {
  const from = mode === "row" ? Math.max(0, index - 100) : 0;
  const tracks = await slice(from, Math.min(count, from + CHUNK));
  if (tracks.length === 0) return;
  if (mode === "shuffle") return playShuffled(context, tracks);
  if (mode === "ordered") return playInOrder(context, tracks);
  await playTracks(context, tracks, Math.min(index - from, tracks.length - 1));
}
