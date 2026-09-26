// In-app keyboard shortcuts (docs/specs/ui-shell-and-views.md, "Atajos de
// teclado"). Defaults below; user changes come from settings.shortcuts.overrides
// (action id → accelerator, "" disables). "Ctrl" means Cmd on macOS.

export type ShortcutAction =
  | "toggle"
  | "next"
  | "previous"
  | "seekForward"
  | "seekBackward"
  | "volumeUp"
  | "volumeDown"
  | "mute"
  | "like"
  | "shuffle"
  | "repeat"
  | "search"
  | "searchSlash"
  | "queue"
  | "lyrics"
  | "palette"
  | "nowPlaying"
  | "back"
  | "forward"
  | "settings";

export const DEFAULT_SHORTCUTS: Record<ShortcutAction, string> = {
  toggle: "Space",
  next: "Ctrl+ArrowRight",
  previous: "Ctrl+ArrowLeft",
  seekForward: "Shift+ArrowRight",
  seekBackward: "Shift+ArrowLeft",
  volumeUp: "Ctrl+ArrowUp",
  volumeDown: "Ctrl+ArrowDown",
  mute: "M",
  like: "Ctrl+L",
  shuffle: "Ctrl+S",
  repeat: "Ctrl+R",
  search: "Ctrl+F",
  searchSlash: "/",
  queue: "Ctrl+Shift+Q",
  lyrics: "Ctrl+Shift+L",
  palette: "Ctrl+K",
  nowPlaying: "Ctrl+Shift+N",
  back: "Alt+ArrowLeft",
  forward: "Alt+ArrowRight",
  settings: "Ctrl+,",
};

export interface Accelerator {
  ctrl: boolean;
  shift: boolean;
  alt: boolean;
  /** Normalized key: lowercase letter/symbol, or a named key ("arrowright", "space"). */
  key: string;
}

/** "Ctrl+Shift+Q" → { ctrl, shift, key: "q" }. Returns null for "" or garbage. */
export function parseAccelerator(text: string): Accelerator | null {
  const parts = text
    .split("+")
    .map((p) => p.trim())
    .filter(Boolean);
  // "Ctrl++" means the plus key.
  if (text.trim().endsWith("++")) parts.push("+");
  if (parts.length === 0) return null;
  const acc: Accelerator = { ctrl: false, shift: false, alt: false, key: "" };
  for (const raw of parts) {
    const p = raw.toLowerCase();
    if (p === "ctrl" || p === "cmd" || p === "commandorcontrol" || p === "control") acc.ctrl = true;
    else if (p === "shift") acc.shift = true;
    else if (p === "alt" || p === "option") acc.alt = true;
    else if (acc.key) return null;
    else acc.key = p;
  }
  return acc.key ? acc : null;
}

const isMac = typeof navigator !== "undefined" && /mac/i.test(navigator.platform);

export function eventKey(e: KeyboardEvent): string {
  if (e.key === " " || e.code === "Space") return "space";
  return e.key.length === 1 ? e.key.toLowerCase() : e.key.toLowerCase();
}

export function matches(acc: Accelerator, e: KeyboardEvent, mac = isMac): boolean {
  const ctrl = mac ? e.metaKey : e.ctrlKey;
  // Printable symbols like "/" may need Shift on some layouts: ignore Shift for them.
  const symbol = acc.key.length === 1 && !/[a-z0-9]/.test(acc.key);
  return (
    eventKey(e) === acc.key &&
    ctrl === acc.ctrl &&
    e.altKey === acc.alt &&
    (symbol || e.shiftKey === acc.shift)
  );
}

/** Effective table: defaults with the user's overrides applied. */
export function resolveShortcuts(
  overrides: Record<string, string> | undefined,
): [ShortcutAction, Accelerator][] {
  const out: [ShortcutAction, Accelerator][] = [];
  for (const [action, def] of Object.entries(DEFAULT_SHORTCUTS) as [ShortcutAction, string][]) {
    const acc = parseAccelerator(overrides?.[action] ?? def);
    if (acc) out.push([action, acc]);
  }
  return out;
}

/** Typing in a field must not trigger single-key shortcuts. */
export function isEditable(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  const tag = el?.tagName;
  if (!el || !tag) return false;
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || el.isContentEditable === true;
}

/**
 * Finds the action for a key event, or null. Plain keys (no Ctrl/Alt) are
 * ignored while typing, and Space is left to focused buttons and links.
 */
export function actionFor(
  table: [ShortcutAction, Accelerator][],
  e: KeyboardEvent,
  mac = isMac,
): ShortcutAction | null {
  const modifier = (mac ? e.metaKey : e.ctrlKey) || e.altKey;
  if (!modifier && isEditable(e.target)) return null;
  const tag = (e.target as HTMLElement | null)?.tagName;
  if (eventKey(e) === "space" && (tag === "BUTTON" || tag === "A")) return null;
  for (const [action, acc] of table) {
    if (matches(acc, e, mac)) return action;
  }
  return null;
}
