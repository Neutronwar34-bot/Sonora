import { describe, expect, it } from "vitest";
import { blockBar } from "../terminal/components";
import { armAngle, needleAngle, segmentTime, toVu, VU_REFERENCE_DBFS } from "./components";

describe("Hi-Fi", () => {
  it("moves the arm from the edge to the label", () => {
    expect(armAngle(0)).toBe(20);
    expect(armAngle(1)).toBe(28);
    expect(armAngle(2)).toBe(28);
  });

  it("formats time for the segment display", () => {
    expect(segmentTime(151_000)).toBe("02:31");
    expect(segmentTime(0)).toBe("00:00");
    expect(segmentTime(200 * 60_000 + 20_000)).toBe("99:20");
  });

  it("reads VU against the reference level on the printed scale", () => {
    expect(toVu(10 ** (VU_REFERENCE_DBFS / 20))).toBeCloseTo(0, 5);
    expect(toVu(0)).toBe(-20);
    expect(toVu(1)).toBe(3);
    expect(needleAngle(-20)).toBeCloseTo(-48);
    expect(needleAngle(3)).toBeCloseTo(48);
    // Voltage scale: 0 VU sits well right of the middle, like a real meter.
    expect(needleAngle(0)).toBeGreaterThan(15);
  });
});

describe("Terminal", () => {
  it("draws block bars of the requested width", () => {
    expect(blockBar(0.5, 8)).toBe("[████░░░░]");
    expect(blockBar(0, 4)).toBe("[░░░░]");
    expect(blockBar(2, 3)).toBe("[███]");
  });
});
