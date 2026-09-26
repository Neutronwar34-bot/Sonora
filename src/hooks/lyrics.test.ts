import { describe, expect, it } from "vitest";
import { activeLine } from "./lyrics";

describe("activeLine", () => {
  const times = [1000, 2000, 2000, 5000];

  it("is -1 before the first line", () => {
    expect(activeLine(times, 999)).toBe(-1);
    expect(activeLine([], 10_000)).toBe(-1);
  });

  it("picks the last line that has started", () => {
    expect(activeLine(times, 1000)).toBe(0);
    expect(activeLine(times, 1999)).toBe(0);
    expect(activeLine(times, 2000)).toBe(2);
    expect(activeLine(times, 4999)).toBe(2);
    expect(activeLine(times, 60_000)).toBe(3);
  });
});
