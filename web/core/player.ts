// Player and queue of the web version, the browser's copy of
// src-tauri/src/player (docs/specs/player-queue.md): the user queue plays
// before the context, shuffle keeps the current song first, repeat one/all,
// radio when the list runs out, and a play counts after 30 s or half the song.
import type {
  PlayContext,
  PlayerStateView,
  PositionUpdate,
  QueueEntry,
  QueueView,
  RepeatMode,
  Track,
} from "../../src/ipc";
import type { Channel } from "../shim/core";
import { emitBus, listenBus } from "./bus";
import { Engine } from "./engine";
import { recordContext, recordPlay } from "./library";
import { data, save } from "./store";
import * as ytm from "./ytm";

type Status = PlayerStateView["status"];

let nextEntry = 1;
const entry = (track: Track, recommended = false): QueueEntry => ({
  entry_id: nextEntry++,
  track,
  ...(recommended ? { recommended } : {}),
});

const st = {
  context: null as PlayContext | null,
  items: [] as QueueEntry[],
  order: [] as number[],
  cursor: -1,
  userQueue: [] as QueueEntry[],
  /** Entries played from the user queue, for "previous". */
  history: [] as QueueEntry[],
  current: null as QueueEntry | null,
  fromUser: false,
  status: "stopped" as Status,
  durationMs: 0,
  shuffle: false,
  smartShuffle: false,
  repeat: "off" as RepeatMode,
  volume: 0.8,
  muted: false,
  error: null as string | null,
  sleep: null as { endsAt: number | null; endOfTrack: boolean } | null,
  /** Listened time of the current song (real playback, not seeks). */
  listenedMs: 0,
  counted: false,
  lastPos: 0,
};

function shuffled(n: number, first: number): number[] {
  const rest = [...Array(n).keys()].filter((i) => i !== first);
  for (let i = rest.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [rest[i], rest[j]] = [rest[j] as number, rest[i] as number];
  }
  // Smart shuffle (desktop F2): avoid the same artist twice in a row.
  if (st.smartShuffle) {
    for (let i = 1; i < rest.length; i++) {
      const prev = st.items[rest[i - 1] as number]?.track.artists[0]?.name;
      if (prev && st.items[rest[i] as number]?.track.artists[0]?.name === prev) {
        const k = rest.findIndex(
          (x, idx) => idx > i && st.items[x]?.track.artists[0]?.name !== prev,
        );
        if (k > 0) [rest[i], rest[k]] = [rest[k] as number, rest[i] as number];
      }
    }
  }
  return first >= 0 ? [first, ...rest] : rest;
}

const engine = new Engine({
  onPlaying: () => setStatus("playing"),
  onPaused: () => {
    if (st.status !== "stopped" && st.status !== "loading") setStatus("paused");
  },
  onBuffering: () => {
    if (st.status === "playing") setStatus("buffering");
  },
  onEnded: () => void advance(true),
  onError: (message) => {
    st.error = message;
    setStatus("paused");
  },
  onDuration: (ms) => {
    if (ms > 0 && Math.abs(ms - st.durationMs) > 500) {
      st.durationMs = ms;
      emitState();
    }
  },
});

function setStatus(s: Status) {
  if (st.status === s) return;
  st.status = s;
  if (s === "playing") st.error = null;
  emitState();
}

export function stateView(): PlayerStateView {
  const pos = st.current ? engine.positionMs() : 0;
  return {
    current: st.current,
    status: st.status,
    position_ms: Math.round(pos),
    duration_ms: Math.round(st.durationMs || (st.current?.track.duration_ms ?? 0)),
    shuffle: st.shuffle,
    smart_shuffle: st.smartShuffle,
    repeat: st.repeat,
    volume: st.volume,
    muted: st.muted,
    has_next: st.userQueue.length > 0 || st.cursor + 1 < st.order.length || st.repeat === "all",
    has_previous: st.cursor > 0 || st.history.length > 0,
    context: st.context,
    error: st.error,
    sleep_timer: st.sleep
      ? { ends_at_ms: st.sleep.endsAt, end_of_track: st.sleep.endOfTrack }
      : null,
  };
}

export function queueView(offset = 0, limit = 100): QueueView {
  const fromContext = st.order.slice(st.cursor + 1).map((i) => st.items[i] as QueueEntry);
  return {
    current: st.current,
    context: st.context,
    next_up: st.userQueue.slice(offset, offset + limit),
    next_from_context: fromContext.slice(offset, offset + limit),
    total_next_up: st.userQueue.length,
    total_from_context: fromContext.length,
  };
}

function emitState() {
  emitBus("player-state-changed", stateView());
  persist();
}
function emitQueue() {
  emitBus("queue-changed", queueView());
  persist();
}

let persistTimer: ReturnType<typeof setTimeout> | null = null;
function persist() {
  if (persistTimer) return;
  persistTimer = setTimeout(() => {
    persistTimer = null;
    data.session = {
      context: st.context,
      items: st.items.map((e) => e.track),
      order: st.order,
      cursor: st.cursor,
      userQueue: st.userQueue.map((e) => e.track),
      current: st.current?.track ?? null,
      fromUser: st.fromUser,
      position: st.current ? engine.positionMs() : 0,
      shuffle: st.shuffle,
      repeat: st.repeat,
      volume: st.volume,
      muted: st.muted,
    };
    save("session");
  }, 2000);
}

/** Restores the last session paused, like the desktop at start. */
export function restore(): void {
  const s = data.session as {
    context: PlayContext | null;
    items: Track[];
    order: number[];
    cursor: number;
    userQueue: Track[];
    current: Track | null;
    fromUser: boolean;
    position: number;
    shuffle: boolean;
    repeat: RepeatMode;
    volume: number;
    muted: boolean;
  } | null;
  if (!s) return;
  st.context = s.context;
  st.items = (s.items ?? []).map((t) => entry(t));
  st.order = s.order?.length === st.items.length ? s.order : st.items.map((_, i) => i);
  st.cursor = Math.min(s.cursor ?? -1, st.order.length - 1);
  st.userQueue = (s.userQueue ?? []).map((t) => entry(t));
  st.shuffle = !!s.shuffle;
  st.repeat = s.repeat ?? "off";
  st.volume = typeof s.volume === "number" ? s.volume : 0.8;
  st.muted = !!s.muted;
  engine.setVolume(st.volume, st.muted);
  if (s.current) {
    st.current =
      !s.fromUser && st.cursor >= 0
        ? (st.items[st.order[st.cursor] as number] ?? entry(s.current))
        : entry(s.current);
    st.fromUser = !!s.fromUser;
    st.durationMs = s.current.duration_ms ?? 0;
    pendingStart = { id: s.current.video_id, ms: s.position ?? 0 };
    st.status = "paused";
  }
}

/** A restored song loads on the first "play", at the saved position. */
let pendingStart: { id: string; ms: number } | null = null;

function start(e: QueueEntry, autoplay = true, atMs = 0) {
  st.current = e;
  st.durationMs = e.track.duration_ms ?? 0;
  st.listenedMs = 0;
  st.counted = false;
  st.lastPos = atMs;
  st.error = null;
  pendingStart = null;
  st.status = autoplay ? "loading" : "paused";
  engine.setVolume(st.volume, st.muted);
  engine.setRate(data.settings?.playback.speed ?? 1);
  engine.load(e.track.video_id, atMs, autoplay);
  emitState();
  emitQueue();
}

export function play(context: PlayContext, tracks: Track[], startIndex: number): void {
  if (tracks.length === 0) return;
  const idx = Math.min(Math.max(0, startIndex), tracks.length - 1);
  st.context = context;
  st.items = tracks.map((t) => entry(t));
  st.order = st.shuffle ? shuffled(st.items.length, idx) : st.items.map((_, i) => i);
  st.cursor = st.shuffle ? 0 : idx;
  st.history = [];
  st.fromUser = false;
  recordContext(context, tracks[idx] ?? null);
  start(st.items[st.order[st.cursor] as number] as QueueEntry);
}

let radioLoading = false;

/** Next song: user queue, then context, then repeat all, then radio. */
async function advance(auto: boolean): Promise<void> {
  countListen();
  if (st.sleep?.endOfTrack && auto) {
    st.sleep = null;
    setStatus("paused");
    return;
  }
  if (auto && st.repeat === "one" && st.current) {
    start(st.current);
    return;
  }
  if (st.current && st.fromUser) st.history.push(st.current);
  const queued = st.userQueue.shift();
  if (queued) {
    st.fromUser = true;
    start(queued);
    return;
  }
  st.fromUser = false;
  if (st.cursor + 1 < st.order.length) {
    st.cursor += 1;
    start(st.items[st.order[st.cursor] as number] as QueueEntry);
    return;
  }
  if (st.repeat === "all" && st.items.length > 0) {
    const last = st.order[st.cursor] ?? -1;
    st.order = st.shuffle
      ? shuffled(st.items.length, -1).sort((a, b) => (a === last ? 1 : b === last ? -1 : 0))
      : st.items.map((_, i) => i);
    st.cursor = 0;
    start(st.items[st.order[0] as number] as QueueEntry);
    return;
  }
  const seed = st.current?.track.video_id;
  if (data.settings?.playback.autoplay_radio !== false && seed && !radioLoading) {
    radioLoading = true;
    try {
      const radio = await ytm.watch(
        { video_id: seed, playlist_id: null, params: null },
        true,
        null,
      );
      const recent = new Set(st.items.map((e) => e.track.video_id));
      const fresh = radio.tracks.filter((t) => !recent.has(t.video_id)).slice(0, 25);
      if (fresh.length > 0) {
        const base = st.items.length;
        st.items.push(...fresh.map((t) => entry(t, true)));
        st.order.push(...fresh.map((_, i) => base + i));
        st.cursor += 1;
        start(st.items[st.order[st.cursor] as number] as QueueEntry);
        return;
      }
    } catch (e) {
      st.error = e instanceof Error ? e.message : String(e);
    } finally {
      radioLoading = false;
    }
  }
  engine.pause();
  setStatus("stopped");
}

function countListen() {
  if (!st.current || st.counted) return;
  const dur = st.durationMs || (st.current.track.duration_ms ?? 0);
  if (st.listenedMs >= 30_000 || (dur > 0 && st.listenedMs >= dur / 2)) {
    st.counted = true;
    if (!data.settings?.playback.private_session) recordPlay(st.current.track);
  }
}

export const actions = {
  toggle() {
    if (st.status === "playing" || st.status === "buffering" || st.status === "loading") {
      engine.pause();
      setStatus("paused");
    } else actions.resume();
  },
  pause() {
    engine.pause();
    setStatus("paused");
  },
  resume() {
    if (!st.current) return;
    if (pendingStart) {
      start(st.current, true, pendingStart.ms);
      return;
    }
    if (st.status === "stopped") {
      start(st.current);
      return;
    }
    void engine.play();
  },
  next() {
    void advance(false);
  },
  previous() {
    if (engine.positionMs() > 3000) {
      engine.seek(0);
      return;
    }
    if (st.fromUser && st.current) {
      st.userQueue.unshift(st.current);
      const prev = st.history.pop();
      if (prev) {
        start(prev);
        return;
      }
      st.fromUser = false;
      const e = st.items[st.order[st.cursor] as number];
      if (e) start(e);
      return;
    }
    if (st.cursor > 0) {
      st.cursor -= 1;
      start(st.items[st.order[st.cursor] as number] as QueueEntry);
    } else engine.seek(0);
  },
  seek(ms: number) {
    st.lastPos = ms;
    if (pendingStart) pendingStart.ms = ms;
    else engine.seek(ms);
    emitState();
  },
  setVolume(v: number | null) {
    st.volume = v ?? 0.8;
    engine.setVolume(st.volume, st.muted);
    emitState();
  },
  setMuted(m: boolean) {
    st.muted = m;
    engine.setVolume(st.volume, st.muted);
    emitState();
  },
  setShuffle(on: boolean) {
    st.shuffle = on;
    const cur = st.order[st.cursor] ?? -1;
    if (st.items.length > 0) {
      if (on) {
        st.order = shuffled(st.items.length, cur);
        st.cursor = cur >= 0 ? 0 : -1;
      } else {
        st.order = st.items.map((_, i) => i);
        st.cursor = cur;
      }
    }
    emitState();
    emitQueue();
  },
  setSmartShuffle(on: boolean) {
    st.smartShuffle = on;
    actions.setShuffle(on || st.shuffle);
  },
  setRepeat(mode: RepeatMode) {
    st.repeat = mode;
    emitState();
  },
  setSleepTimer(minutes: number | null, endOfTrack: boolean) {
    if (sleepTimer) clearTimeout(sleepTimer);
    sleepTimer = null;
    if (endOfTrack) st.sleep = { endsAt: null, endOfTrack: true };
    else if (minutes && minutes > 0) {
      const endsAt = Date.now() + minutes * 60_000;
      st.sleep = { endsAt, endOfTrack: false };
      sleepTimer = setTimeout(() => {
        st.sleep = null;
        actions.pause();
      }, minutes * 60_000);
    } else st.sleep = null;
    emitState();
  },
  setRate(rate: number) {
    engine.setRate(rate);
  },
};
let sleepTimer: ReturnType<typeof setTimeout> | null = null;

export const queue = {
  playNext(tracks: Track[]) {
    st.userQueue.unshift(...tracks.map((t) => entry(t)));
    if (!st.current) void advance(false);
    emitQueue();
    emitState();
  },
  add(tracks: Track[]) {
    st.userQueue.push(...tracks.map((t) => entry(t)));
    if (!st.current) void advance(false);
    emitQueue();
    emitState();
  },
  remove(ids: number[]) {
    const drop = new Set(ids);
    st.userQueue = st.userQueue.filter((e) => !drop.has(e.entry_id));
    const head = st.order.slice(0, st.cursor + 1);
    const tail = st.order
      .slice(st.cursor + 1)
      .filter((i) => !drop.has(st.items[i]?.entry_id ?? -1));
    st.order = [...head, ...tail];
    emitQueue();
    emitState();
  },
  move(id: number, index: number) {
    const from = st.userQueue.findIndex((e) => e.entry_id === id);
    if (from < 0) return;
    const [e] = st.userQueue.splice(from, 1);
    if (e) st.userQueue.splice(Math.min(Math.max(0, index), st.userQueue.length), 0, e);
    emitQueue();
  },
  clear() {
    st.userQueue = [];
    emitQueue();
    emitState();
  },
};

// 4 Hz position, like the desktop channel; also counts listened time.
const channels = new Set<Channel<PositionUpdate>>();
export function subscribePosition(ch: Channel<PositionUpdate>): void {
  channels.add(ch);
}
setInterval(() => {
  if (!st.current || (st.status !== "playing" && st.status !== "buffering")) return;
  const pos = engine.positionMs();
  const delta = pos - st.lastPos;
  if (delta > 0 && delta < 2000) st.listenedMs += delta;
  st.lastPos = pos;
  if (!st.counted) countListen();
  const dur = st.durationMs || engine.durationMs();
  for (const ch of channels) ch.onmessage({ pos_ms: Math.round(pos), dur_ms: Math.round(dur) });
}, 250);

// Lock screen and media keys (the desktop does it with the OS integration).
const media = typeof navigator !== "undefined" ? navigator.mediaSession : undefined;
if (media) {
  media.setActionHandler("play", () => actions.resume());
  media.setActionHandler("pause", () => actions.pause());
  media.setActionHandler("nexttrack", () => actions.next());
  media.setActionHandler("previoustrack", () => actions.previous());
  media.setActionHandler(
    "seekto",
    (d) => d.seekTime !== undefined && actions.seek(d.seekTime * 1000),
  );
}
let lastMeta = "";
listenBus("player-state-changed", (e) => {
  const s = e.payload as PlayerStateView;
  const t = s.current?.track;
  if (!media || !t) return;
  media.playbackState = s.status === "playing" ? "playing" : "paused";
  if (lastMeta === t.video_id) return;
  lastMeta = t.video_id;
  media.metadata = new MediaMetadata({
    title: t.title,
    artist: t.artists.map((a) => a.name).join(", "),
    album: t.album?.title ?? "",
    artwork: t.thumbnail ? [{ src: t.thumbnail.url, sizes: "512x512" }] : [],
  });
});
