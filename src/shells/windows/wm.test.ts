import { describe, expect, it } from "vitest";
import {
  clampRect,
  defaultLayout,
  MIN_H,
  MIN_W,
  nextInCycle,
  raise,
  TASKBAR,
  type WinId,
} from "./wm";

const vp = { width: 1280, height: 720 };

describe("window manager", () => {
  it("keeps windows usable inside the desktop", () => {
    // Too small grows to the minimum.
    expect(clampRect({ x: 10, y: 10, w: 50, h: 20 }, vp)).toMatchObject({ w: MIN_W, h: MIN_H });
    // Dragged far off: a grip of the title bar stays on screen.
    const off = clampRect({ x: 5000, y: 5000, w: 400, h: 300 }, vp);
    expect(off.x).toBeLessThan(vp.width);
    expect(off.y).toBeLessThan(vp.height - TASKBAR);
    const left = clampRect({ x: -5000, y: -50, w: 400, h: 300 }, vp);
    expect(left.x + left.w).toBeGreaterThan(0);
    expect(left.y).toBe(0);
    // Never taller than the desktop.
    expect(clampRect({ x: 0, y: 0, w: 400, h: 5000 }, vp).h).toBe(vp.height - TASKBAR);
  });

  it("lays out the three windows inside the screen", () => {
    const layout = defaultLayout(vp);
    for (const w of Object.values(layout)) {
      expect(w.x).toBeGreaterThanOrEqual(0);
      expect(w.x + w.w).toBeLessThanOrEqual(vp.width);
      expect(w.y + w.h).toBeLessThanOrEqual(vp.height - TASKBAR);
    }
  });

  it("raises and cycles through visible windows", () => {
    const order: WinId[] = ["panel", "explorer", "player"];
    expect(raise(order, "panel")).toEqual(["explorer", "player", "panel"]);
    expect(nextInCycle(order, () => true)).toBe("panel");
    expect(nextInCycle(order, (id) => id !== "panel")).toBe("explorer");
    expect(nextInCycle(order, (id) => id === "player")).toBe("player");
    expect(nextInCycle(order, () => false)).toBeNull();
  });
});
