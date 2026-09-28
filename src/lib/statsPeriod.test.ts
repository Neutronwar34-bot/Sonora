import { describe, expect, it } from "vitest";
import { localOffsetMinutes, peakIndex, periodRange } from "./statsPeriod";
import { fitFontSize } from "./wrappedImage";

describe("periodRange", () => {
  const now = new Date(2026, 8, 28, 15, 30);
  const nowSec = Math.floor(now.getTime() / 1000);

  it("covers the last 7 and 30 days", () => {
    expect(periodRange("week", now).from).toBe(nowSec - 7 * 86_400);
    expect(periodRange("month", now).from).toBe(nowSec - 30 * 86_400);
  });

  it("starts this year at local midnight on January 1st", () => {
    const { from } = periodRange("year", now);
    const start = new Date(from * 1000);
    expect([start.getFullYear(), start.getMonth(), start.getDate(), start.getHours()]).toEqual([
      2026, 0, 1, 0,
    ]);
  });

  it("ends just after now and all time starts at zero", () => {
    const r = periodRange("all", now);
    expect(r.from).toBe(0);
    expect(r.to).toBeGreaterThan(nowSec);
  });

  it("reports the offset east of UTC", () => {
    expect(localOffsetMinutes(now)).toBe(-now.getTimezoneOffset());
  });
});

describe("peakIndex", () => {
  it("finds the first largest value", () => {
    expect(peakIndex([0, 3, 5, 5, 1])).toBe(2);
  });

  it("is null without data", () => {
    expect(peakIndex([0, 0, 0])).toBeNull();
    expect(peakIndex([])).toBeNull();
  });
});

describe("fitFontSize", () => {
  // Text 10 characters wide at 0.6 em per character.
  const measure = (size: number) => size * 0.6 * 10;

  it("keeps the largest size that fits", () => {
    expect(fitFontSize(measure, 600, 200, 40)).toBe(100);
  });

  it("stops at the minimum", () => {
    expect(fitFontSize(measure, 100, 200, 40)).toBe(40);
  });
});
