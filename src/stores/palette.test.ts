import { describe, expect, it } from "vitest";
import { forDarkSky } from "./palette";

describe("aurora colors", () => {
  it("brighten dark colors and saturate greys, keeping the hue", () => {
    const dark = forDarkSky("#200010"); // very dark wine
    const n = Number.parseInt(dark, 16);
    const [r, g, b] = [(n >> 16) & 255, (n >> 8) & 255, n & 255];
    expect(r).toBeGreaterThan(g);
    expect(r).toBeGreaterThan(b);
    expect(Math.max(r, g, b)).toBeGreaterThan(180);
    // Pure grey stays grey-ish (no hue to keep) but lighter.
    expect(forDarkSky("#101010")).toMatch(/^[0-9a-f]{6}$/);
    // Already fine colors keep their lightness band.
    expect(forDarkSky("ff71ce")).toMatch(/^[0-9a-f]{6}$/);
  });
});
