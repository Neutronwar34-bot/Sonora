// Gamepad support (Xbox, PlayStation and generic pads with the "standard" layout). Sonora can be
// driven from the couch: the D-pad and left stick send arrow keys to whatever has focus (lists
// already handle them) and, when nobody uses the key, move focus to the nearest control in that
// direction. A selects, B goes back. The loop only runs while a pad is connected, so it costs
// nothing otherwise.

export type Dir = "up" | "down" | "left" | "right";

/** What a pad button does. */
export type PadCommand =
  | { kind: "move"; dir: Dir }
  | { kind: "accept" }
  | { kind: "cancel" }
  | {
      kind: "action";
      action: "toggle" | "next" | "previous" | "volumeUp" | "volumeDown" | "search" | "queue";
    };

/** Standard mapping (https://w3c.github.io/gamepad/#remapping). */
export const PAD_BUTTONS: Record<number, PadCommand> = {
  0: { kind: "accept" }, // A / Cross
  1: { kind: "cancel" }, // B / Circle
  2: { kind: "action", action: "toggle" }, // X / Square
  3: { kind: "action", action: "search" }, // Y / Triangle
  4: { kind: "action", action: "previous" }, // LB
  5: { kind: "action", action: "next" }, // RB
  6: { kind: "action", action: "volumeDown" }, // LT
  7: { kind: "action", action: "volumeUp" }, // RT
  8: { kind: "action", action: "queue" }, // View / Select
  9: { kind: "action", action: "toggle" }, // Menu / Start
  12: { kind: "move", dir: "up" },
  13: { kind: "move", dir: "down" },
  14: { kind: "move", dir: "left" },
  15: { kind: "move", dir: "right" },
};

/** Buttons that repeat while held (directions and volume). */
const REPEATS = new Set([6, 7, 12, 13, 14, 15]);
export const REPEAT_DELAY_MS = 400;
export const REPEAT_EVERY_MS = 120;
const STICK_DEAD = 0.5;

/** Direction of a stick, or null inside the dead zone. The bigger axis wins. */
export function stickDir(x: number, y: number, dead = STICK_DEAD): Dir | null {
  if (Math.max(Math.abs(x), Math.abs(y)) < dead) return null;
  if (Math.abs(x) > Math.abs(y)) return x > 0 ? "right" : "left";
  return y > 0 ? "down" : "up";
}

export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

/**
 * Index of the nearest box in a direction from `from`, or -1. A box counts if its center lies in
 * that direction; distance along the direction weighs less than the sideways offset, so moving
 * down picks what is below and roughly aligned rather than something far to the side.
 */
export function nearestBox(from: Box, boxes: readonly Box[], dir: Dir): number {
  const fx = from.left + from.width / 2;
  const fy = from.top + from.height / 2;
  // First pass: only what lies inside a cone in that direction; if nothing does, anything ahead.
  for (const cone of [true, false]) {
    const i = pickNearest(fx, fy, boxes, dir, cone);
    if (i >= 0) return i;
  }
  return -1;
}

function pickNearest(
  fx: number,
  fy: number,
  boxes: readonly Box[],
  dir: Dir,
  cone: boolean,
): number {
  let best = -1;
  let bestScore = Number.POSITIVE_INFINITY;
  boxes.forEach((b, i) => {
    const bx = b.left + b.width / 2;
    const by = b.top + b.height / 2;
    const dx = bx - fx;
    const dy = by - fy;
    const along = dir === "up" ? -dy : dir === "down" ? dy : dir === "left" ? -dx : dx;
    const side = dir === "up" || dir === "down" ? Math.abs(dx) : Math.abs(dy);
    if (along <= 1 || (cone && side > along)) return;
    const score = along + side * 2;
    if (score < bestScore) {
      bestScore = score;
      best = i;
    }
  });
  return best;
}

/** Tracks held buttons and returns the ones that fire now (first press and repeats). */
export class PadState {
  private held = new Map<number, number>();

  /** `pressed`: indices down this frame (buttons, plus 100+ for stick directions). */
  update(pressed: ReadonlySet<number>, now: number): number[] {
    const fire: number[] = [];
    for (const id of [...this.held.keys()]) if (!pressed.has(id)) this.held.delete(id);
    for (const id of pressed) {
      const next = this.held.get(id);
      if (next === undefined) {
        fire.push(id);
        this.held.set(id, now + REPEAT_DELAY_MS);
      } else if (REPEATS.has(id >= 100 ? id - 100 : id) && now >= next) {
        fire.push(id);
        this.held.set(id, now + REPEAT_EVERY_MS);
      }
    }
    return fire;
  }
}

/** Stick directions use ids 112–115 and act like the D-pad (12–15). */
const STICK_IDS: Record<Dir, number> = { up: 112, down: 113, left: 114, right: 115 };

/** What a fired id means (a button, or a stick direction). */
export function commandFor(id: number): PadCommand | undefined {
  return PAD_BUTTONS[id >= 100 ? id - 100 : id];
}

/** Ids pressed on a pad this frame. */
export function pressedIds(pad: Pick<Gamepad, "buttons" | "axes">): Set<number> {
  const out = new Set<number>();
  pad.buttons.forEach((b, i) => {
    if (b.pressed || b.value > 0.5) out.add(i);
  });
  const dir = stickDir(pad.axes[0] ?? 0, pad.axes[1] ?? 0);
  if (dir) out.add(STICK_IDS[dir]);
  return out;
}

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

function visible(el: HTMLElement): boolean {
  const r = el.getBoundingClientRect();
  return (
    r.width > 0 &&
    r.height > 0 &&
    r.bottom > 0 &&
    r.right > 0 &&
    r.top < innerHeight &&
    r.left < innerWidth
  );
}

/** Sends a key to the focused element; true if someone handled it (preventDefault). */
function sendKey(key: string): boolean {
  const target = (document.activeElement as HTMLElement | null) ?? document.body;
  const ev = new KeyboardEvent("keydown", { key, code: key, bubbles: true, cancelable: true });
  target.dispatchEvent(ev);
  target.dispatchEvent(new KeyboardEvent("keyup", { key, code: key, bubbles: true }));
  return ev.defaultPrevented;
}

/** Moves focus to the nearest visible control in that direction (inside an open dialog, if any). */
function moveFocus(dir: Dir): void {
  const dialog = document.querySelector<HTMLElement>("dialog[open]");
  const root = dialog ?? document.body;
  const all = [...root.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(visible);
  if (!all.length) return;
  const active = document.activeElement as HTMLElement | null;
  if (!active || active === document.body || !root.contains(active)) {
    all[0]?.focus();
    return;
  }
  const others = all.filter((el) => el !== active && !el.contains(active));
  const i = nearestBox(
    active.getBoundingClientRect(),
    others.map((el) => el.getBoundingClientRect()),
    dir,
  );
  const next = others[i];
  if (next) {
    next.focus();
    next.scrollIntoView({ block: "nearest", inline: "nearest" });
  }
}

const ARROW: Record<Dir, string> = {
  up: "ArrowUp",
  down: "ArrowDown",
  left: "ArrowLeft",
  right: "ArrowRight",
};

export interface GamepadHandlers {
  action: (action: Extract<PadCommand, { kind: "action" }>["action"]) => void;
  back: () => void;
}

/** Runs one command against the page. */
export function runCommand(cmd: PadCommand, h: GamepadHandlers): void {
  const active = document.activeElement as HTMLElement | null;
  const typing = active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement;
  if (cmd.kind === "move") {
    // In a text box, up and down leave it; left and right move the caret.
    if (typing && (cmd.dir === "left" || cmd.dir === "right")) return;
    if (!typing && sendKey(ARROW[cmd.dir])) return;
    moveFocus(cmd.dir);
  } else if (cmd.kind === "accept") {
    if (!active || active === document.body) {
      moveFocus("down");
      return;
    }
    if (!typing && !sendKey("Enter")) active.click();
  } else if (cmd.kind === "cancel") {
    if (!sendKey("Escape") && !document.querySelector("dialog[open]")) h.back();
  } else h.action(cmd.action);
}

/** Starts listening for pads. Returns a function that stops everything. */
export function startGamepad(h: GamepadHandlers): () => void {
  if (typeof navigator === "undefined" || !navigator.getGamepads) return () => {};
  const state = new PadState();
  let raf = 0;
  const loop = (now: number) => {
    const pads = navigator.getGamepads().filter((p): p is Gamepad => !!p && p.connected);
    if (!pads.length) {
      raf = 0;
      return;
    }
    const pressed = new Set<number>();
    for (const p of pads) for (const id of pressedIds(p)) pressed.add(id);
    // Only while the window is visible and focused: a pad in another game does not drive Sonora.
    if (document.hasFocus()) {
      for (const id of state.update(pressed, now)) {
        const cmd = commandFor(id);
        if (cmd) runCommand(cmd, h);
      }
    } else state.update(new Set(), now);
    raf = requestAnimationFrame(loop);
  };
  const wake = () => {
    if (!raf) raf = requestAnimationFrame(loop);
  };
  window.addEventListener("gamepadconnected", wake);
  wake();
  return () => {
    window.removeEventListener("gamepadconnected", wake);
    cancelAnimationFrame(raf);
    raf = 0;
  };
}
