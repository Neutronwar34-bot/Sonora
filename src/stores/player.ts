// Reactive mirror of the player state owned by Rust (see docs/specs/player-queue.md).
// Updated by `player-state-changed` events and the 4 Hz position channel.
import { createSignal } from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import { t } from "../i18n";
import { events, ipc, type PlayerStateView, type QueueView } from "../ipc";
import { blurUrl, imgUrl } from "../lib/images";
import { settings } from "./settings";
import { showToast } from "./ui";

const [player, setPlayer] = createStore<{ value: PlayerStateView | null }>({ value: null });
const [queue, setQueue] = createStore<{ value: QueueView | null }>({ value: null });

/** Last reported position and when it arrived, for smooth interpolation. */
const [position, setPosition] = createSignal({ ms: 0, durMs: 0, at: 0 });

export { player, position, queue };

/** Covers of the next songs, fetched ahead (bar, queue, now playing, the
 *  blurred backdrop): a new song shows its picture with its title. */
const warmed = new Set<string>();
function warmCovers(view: QueueView | null) {
  const next = [...(view?.next_up ?? []), ...(view?.next_from_context ?? [])].slice(0, 3);
  for (const e of next) {
    const url = e.track.thumbnail?.url;
    if (!url || warmed.has(url)) continue;
    warmed.add(url);
    for (const src of [imgUrl(url, 56), imgUrl(url, 40), imgUrl(url, 512), blurUrl(url)]) {
      if (!src) continue;
      const img = new Image();
      img.decoding = "async";
      img.src = src;
    }
  }
  if (warmed.size > 500) warmed.clear();
}

let started = false;

/** Subscribes to player events and loads the initial state. Safe to call twice. */
export async function loadPlayer(): Promise<void> {
  if (started) return;
  started = true;
  await events.playerStateChanged.listen((e) => {
    setPlayer("value", reconcile(e.payload));
    setPosition({ ms: e.payload.position_ms, durMs: e.payload.duration_ms, at: performance.now() });
  });
  await events.queueChanged.listen((e) => {
    setQueue("value", reconcile(e.payload));
    warmCovers(e.payload);
  });
  await events.segmentSkipped.listen(() => showToast(t("player.segmentSkipped")));
  await ipc.playerSubscribePosition((p) =>
    setPosition({ ms: p.pos_ms, durMs: p.dur_ms, at: performance.now() }),
  );
  const [state, q] = await Promise.all([ipc.playerState(), ipc.queueGet(0, 100)]);
  setPlayer("value", reconcile(state));
  setQueue("value", reconcile(q));
  setPosition({ ms: state.position_ms, durMs: state.duration_ms, at: performance.now() });
}

/**
 * Current position in ms, interpolated between 4 Hz updates while playing.
 * Call it inside a requestAnimationFrame loop only while the progress bar is visible.
 */
export function interpolatedPosition(now = performance.now()): number {
  const p = position();
  const playing = player.value?.status === "playing";
  // Between engine updates the song moves at the playback speed (at 2× the
  // bar used to lag and then jump ahead; at 0.5× run ahead and jump back).
  const speed = settings.value?.playback.speed ?? 1;
  const ms = playing ? p.ms + (now - p.at) * speed : p.ms;
  return p.durMs > 0 ? Math.min(ms, p.durMs) : ms;
}

export const playerActions = {
  toggle: () => ipc.playerToggle(),
  next: () => ipc.playerNext(),
  previous: () => ipc.playerPrevious(),
  seek: (ms: number) => {
    setPosition((p) => ({ ...p, ms, at: performance.now() }));
    return ipc.playerSeek(ms);
  },
  setVolume: (v: number) => ipc.playerSetVolume(v),
  toggleMute: () => ipc.playerSetMuted(!(player.value?.muted ?? false)),
  /** Off → shuffle → smart shuffle (with recommendations) → off. */
  toggleShuffle: () => {
    const p = player.value;
    if (!p?.shuffle) return ipc.playerSetShuffle(true);
    if (!p.smart_shuffle) return ipc.playerSetSmartShuffle(true);
    return ipc.playerSetShuffle(false);
  },
  cycleRepeat: () => {
    const next = { off: "all", all: "one", one: "off" } as const;
    return ipc.playerSetRepeat(next[player.value?.repeat ?? "off"]);
  },
};
