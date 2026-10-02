import { describe, expect, it } from "vitest";
import { syncStep } from "./videoSync";

describe("syncStep", () => {
  it("leaves a video within 300 ms alone", () => {
    expect(syncStep(10_000, 10_250)).toEqual({ playbackRate: 1 });
    expect(syncStep(10_250, 10_000, 1.25)).toEqual({ playbackRate: 1.25 });
  });

  it("catches up or waits gently on small drifts", () => {
    expect(syncStep(10_000, 10_600).playbackRate).toBeCloseTo(1.03);
    expect(syncStep(10_600, 10_000).playbackRate).toBeCloseTo(0.97);
    expect(syncStep(10_000, 11_500).seekTo).toBeUndefined();
  });

  it("seeks only on large drifts", () => {
    expect(syncStep(0, 42_000)).toEqual({ seekTo: 42, playbackRate: 1 });
    expect(syncStep(50_000, 42_000, 0.8)).toEqual({ seekTo: 42, playbackRate: 0.8 });
  });
});
