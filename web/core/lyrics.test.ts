import { describe, expect, it } from "vitest";
import { parseLrc } from "./lyrics";

describe("parseLrc", () => {
  it("reads timed lines and skips the rest", () => {
    const lines = parseLrc("[ar: Morat]\n[00:12.50] Primera línea\n[01:02.00]Segunda\nsin tiempo");
    expect(lines).toEqual([
      { time_ms: 12_500, text: "Primera línea" },
      { time_ms: 62_000, text: "Segunda" },
    ]);
  });
});
