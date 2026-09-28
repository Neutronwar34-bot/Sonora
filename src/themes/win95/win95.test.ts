import { describe, expect, it } from "vitest";
import { ICONS, PALETTE, runs } from "./icons";

describe("Win95 pixel icons", () => {
  it("are 16×16 and use only palette colours", () => {
    for (const [name, rows] of Object.entries(ICONS)) {
      expect(rows.length, name).toBe(16);
      for (const row of rows) {
        expect(row.length, `${name}: ${row}`).toBe(16);
        for (const ch of row) {
          expect(ch === "." || ch in PALETTE, `${name}: ${ch}`).toBe(true);
        }
      }
    }
  });

  it("merge horizontal runs and skip transparency", () => {
    expect(runs(["..kk.w", "rrrrrr"])).toEqual([
      [2, 0, 2, "#000000"],
      [5, 0, 1, "#ffffff"],
      [0, 1, 6, "#ff0000"],
    ]);
  });
});
