import { describe, expect, it } from "vitest";
import {
  commandFor,
  nearestBox,
  PadState,
  pressedIds,
  REPEAT_DELAY_MS,
  REPEAT_EVERY_MS,
  stickDir,
} from "./gamepad";

const box = (left: number, top: number) => ({ left, top, width: 100, height: 40 });

describe("gamepad", () => {
  it("stick: dead zone, and the bigger axis wins", () => {
    expect(stickDir(0.2, -0.3)).toBeNull();
    expect(stickDir(0.9, 0.4)).toBe("right");
    expect(stickDir(-0.3, -0.8)).toBe("up");
  });

  it("nearest control in a direction prefers what is aligned", () => {
    const from = box(100, 100);
    const boxes = [box(400, 160), box(110, 200), box(100, 0)];
    expect(nearestBox(from, boxes, "down")).toBe(1);
    expect(nearestBox(from, boxes, "up")).toBe(2);
    expect(nearestBox(from, boxes, "right")).toBe(0);
    expect(nearestBox(from, boxes, "left")).toBe(-1);
  });

  it("fires on press, repeats directions while held, not A", () => {
    const s = new PadState();
    expect(s.update(new Set([13, 0]), 0)).toEqual([13, 0]);
    expect(s.update(new Set([13, 0]), REPEAT_DELAY_MS - 1)).toEqual([]);
    expect(s.update(new Set([13, 0]), REPEAT_DELAY_MS)).toEqual([13]);
    expect(s.update(new Set([13, 0]), REPEAT_DELAY_MS + REPEAT_EVERY_MS)).toEqual([13]);
    expect(s.update(new Set(), 2000)).toEqual([]);
    expect(s.update(new Set([0]), 2001)).toEqual([0]);
  });

  it("the left stick acts like the D-pad", () => {
    const ids = pressedIds({ buttons: [], axes: [0, 0.9] } as unknown as Gamepad);
    expect([...ids]).toEqual([113]);
    expect(commandFor(113)).toEqual({ kind: "move", dir: "down" });
    expect(commandFor(5)).toEqual({ kind: "action", action: "next" });
  });
});
