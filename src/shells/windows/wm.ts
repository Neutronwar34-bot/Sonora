// Window manager of the `windows` shell: position, size, stacking order,
// minimized/maximized state, saved per theme (docs/specs/theme-engine.md,
// "windows"). Pure helpers are exported for tests.
import { createStore } from "solid-js/store";

export type WinId = "explorer" | "player" | "panel";

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface WinState extends Rect {
  minimized: boolean;
  maximized: boolean;
}

export interface Viewport {
  width: number;
  height: number;
}

/** Height kept free for the taskbar. */
export const TASKBAR = 32;
/** Smallest window. */
export const MIN_W = 240;
export const MIN_H = 120;
/** Part of the title bar that must stay reachable when dragging off-screen. */
const GRIP = 48;

/** Keeps a window usable: minimum size, inside the desktop, title bar reachable. */
export function clampRect(r: Rect, vp: Viewport): Rect {
  const desktopH = Math.max(MIN_H, vp.height - TASKBAR);
  const w = Math.min(Math.max(r.w, MIN_W), Math.max(MIN_W, vp.width));
  const h = Math.min(Math.max(r.h, MIN_H), desktopH);
  const x = Math.min(Math.max(r.x, GRIP - w), vp.width - GRIP);
  const y = Math.min(Math.max(r.y, 0), desktopH - 24);
  return { x: Math.round(x), y: Math.round(y), w: Math.round(w), h: Math.round(h) };
}

/** Default layout for a viewport: explorer large, player bottom right, panel right. */
export function defaultLayout(vp: Viewport): Record<WinId, WinState> {
  const desktopH = vp.height - TASKBAR;
  const base = { minimized: false, maximized: false };
  return {
    explorer: {
      ...base,
      ...clampRect({ x: 72, y: 16, w: vp.width * 0.62, h: desktopH * 0.8 }, vp),
    },
    player: {
      ...base,
      ...clampRect({ x: vp.width - 452, y: desktopH - 236, w: 420, h: 220 }, vp),
    },
    panel: {
      ...base,
      ...clampRect({ x: vp.width - 372, y: 16, w: 340, h: desktopH * 0.55 }, vp),
    },
  };
}

/** Moves `id` to the top of the stacking order (last = front). */
export function raise(order: WinId[], id: WinId): WinId[] {
  return [...order.filter((w) => w !== id), id];
}

/** Next window for Ctrl+Tab: the one just below the front one that is visible. */
export function nextInCycle(order: WinId[], visible: (id: WinId) => boolean): WinId | null {
  const shown = order.filter(visible);
  if (shown.length < 2) return shown[0] ?? null;
  // Bring the bottom-most visible window to the front: cycles through all of them.
  return shown[0] ?? null;
}

const STORAGE = "sonora.windows.";

interface Saved {
  wins: Partial<Record<WinId, WinState>>;
  order: WinId[];
}

function load(theme: string): Saved | null {
  try {
    const raw = localStorage.getItem(STORAGE + theme);
    return raw ? (JSON.parse(raw) as Saved) : null;
  } catch {
    return null;
  }
}

function save(theme: string, data: Saved) {
  try {
    localStorage.setItem(STORAGE + theme, JSON.stringify(data));
  } catch {
    // Storage unavailable: positions simply reset next time.
  }
}

/** A window manager for one theme. */
export function createWindowManager(theme: () => string, viewport: () => Viewport) {
  const initial = (): Saved => {
    const defaults = defaultLayout(viewport());
    const saved = load(theme());
    const wins = { ...defaults };
    for (const id of Object.keys(defaults) as WinId[]) {
      const s = saved?.wins[id];
      if (s) wins[id] = { ...s, ...clampRect(s, viewport()) };
    }
    return { wins, order: saved?.order?.length ? saved.order : ["panel", "explorer", "player"] };
  };
  const [state, setState] = createStore<{ wins: Record<WinId, WinState>; order: WinId[] }>(
    initial() as { wins: Record<WinId, WinState>; order: WinId[] },
  );
  const persist = () => save(theme(), { wins: state.wins, order: state.order });

  return {
    state,
    /** Stacking position (higher = in front). */
    z: (id: WinId) => state.order.indexOf(id) + 1,
    front: () => state.order[state.order.length - 1],
    focus(id: WinId) {
      if (state.wins[id].minimized) setState("wins", id, "minimized", false);
      setState("order", raise(state.order, id));
      persist();
    },
    moveTo(id: WinId, x: number, y: number) {
      const r = clampRect({ ...state.wins[id], x, y }, viewport());
      setState("wins", id, { x: r.x, y: r.y });
      persist();
    },
    resizeTo(id: WinId, w: number, h: number) {
      const r = clampRect({ ...state.wins[id], w, h }, viewport());
      setState("wins", id, { w: r.w, h: r.h });
      persist();
    },
    minimize(id: WinId) {
      setState("wins", id, "minimized", true);
      persist();
    },
    toggleMaximize(id: WinId) {
      setState("wins", id, "maximized", (m) => !m);
      setState("order", raise(state.order, id));
      persist();
    },
    /** Taskbar button: minimize the front window, otherwise bring it forward. */
    taskbarClick(id: WinId) {
      const w = state.wins[id];
      if (!w.minimized && state.order[state.order.length - 1] === id) {
        setState("wins", id, "minimized", true);
      } else {
        setState("wins", id, "minimized", false);
        setState("order", raise(state.order, id));
      }
      persist();
    },
    /** Keeps every window inside a smaller window/screen. */
    refit() {
      for (const id of Object.keys(state.wins) as WinId[]) {
        const r = clampRect(state.wins[id], viewport());
        setState("wins", id, r);
      }
    },
    reset() {
      const d = defaultLayout(viewport());
      setState({ wins: d, order: ["panel", "explorer", "player"] });
      persist();
    },
  };
}

export type WindowManager = ReturnType<typeof createWindowManager>;
