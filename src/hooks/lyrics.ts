// Lyrics of the current track: fetched through IPC, the active line follows
// the smoothed position, and the per-track offset is saved as it changes.
import { createEffect, createMemo, createResource, createSignal, on, untrack } from "solid-js";
import { useSmoothPosition } from "../components/PlayerBar";
import { ipc, type LyricsView } from "../ipc";
import { player, playerActions } from "../stores/player";

export const MAX_OFFSET_MS = 5000;

/** Index of the last line whose time is ≤ `ms` (-1 before the first). */
export function activeLine(times: readonly (number | null)[], ms: number): number {
  let lo = 0;
  let hi = times.length - 1;
  let found = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if ((times[mid] ?? 0) <= ms) {
      found = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return found;
}

export function useLyrics() {
  const track = () => player.value?.current?.track ?? null;
  const id = createMemo(() => track()?.video_id);
  const [lyrics] = createResource(id, () => {
    const tr = untrack(track);
    return tr ? ipc.lyricsGet(tr) : null;
  });
  /** The loaded lyrics, or undefined while loading or after an error. */
  const data = (): LyricsView | null | undefined => (lyrics.error ? undefined : lyrics());

  const [offset, setOffset] = createSignal(0);
  createEffect(on(data, (l) => setOffset(l?.offset_ms ?? 0)));

  const lines = createMemo(() =>
    (data()?.lines ?? []).map((l) => ({ timeMs: l.time_ms, text: l.text })),
  );
  const times = createMemo(() => lines().map((l) => l.timeMs));
  const pos = useSmoothPosition();
  // Positive offsets show lines later.
  const active = createMemo(() => (data()?.synced ? activeLine(times(), pos() - offset()) : -1));

  let saveTimer = 0;
  const changeOffset = (ms: number) => {
    const value = Math.max(-MAX_OFFSET_MS, Math.min(MAX_OFFSET_MS, Math.round(ms)));
    setOffset(value);
    const trackId = id();
    if (!trackId) return;
    clearTimeout(saveTimer);
    saveTimer = window.setTimeout(
      () => void ipc.lyricsSetOffset(trackId, value).catch(() => undefined),
      400,
    );
  };

  return {
    track,
    lyrics,
    data,
    lines,
    active,
    offset,
    changeOffset,
    seekTo: (ms: number) => playerActions.seek(ms + offset()),
  };
}
