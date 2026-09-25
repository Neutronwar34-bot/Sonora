import { describe, expect, it } from "vitest";
import { clickRow, emptySelection, moveFocus, selectAll, selectedIndices } from "./selection";

const idx = (s: Parameters<typeof selectedIndices>[0]) => selectedIndices(s);

describe("track list selection", () => {
  it("plain click selects one row", () => {
    let s = clickRow(emptySelection, 3);
    s = clickRow(s, 5);
    expect(idx(s)).toEqual([5]);
  });

  it("ctrl toggles rows", () => {
    let s = clickRow(emptySelection, 1);
    s = clickRow(s, 4, { ctrl: true });
    s = clickRow(s, 1, { ctrl: true });
    expect(idx(s)).toEqual([4]);
  });

  it("shift selects a range from the anchor, in both directions", () => {
    let s = clickRow(emptySelection, 5);
    s = clickRow(s, 2, { shift: true });
    expect(idx(s)).toEqual([2, 3, 4, 5]);
    s = clickRow(s, 7, { shift: true });
    expect(idx(s)).toEqual([5, 6, 7]);
  });

  it("ctrl+shift adds a range to the existing selection", () => {
    let s = clickRow(emptySelection, 0);
    s = clickRow(s, 5, { ctrl: true });
    s = clickRow(s, 7, { ctrl: true, shift: true });
    expect(idx(s)).toEqual([0, 5, 6, 7]);
  });

  it("select all and keyboard focus", () => {
    expect(idx(selectAll(3))).toEqual([0, 1, 2]);
    let s = moveFocus(emptySelection, 1, 10);
    expect(s.focus).toBe(0);
    s = moveFocus(s, 1, 10);
    s = moveFocus(s, 2, 10, true);
    expect(idx(s)).toEqual([1, 2, 3]);
    s = moveFocus(s, 100, 10);
    expect(s.focus).toBe(9);
  });
});
