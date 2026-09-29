import { describe, expect, it } from "vitest";
import { syncStep } from "./videoSync";

describe("syncStep", () => {
  it("leaves a video within 150 ms alone", () => {
    expect(syncStep(10_000, 10_100)).toEqual({ playbackRate: 1 });
    expect(syncStep(10_100, 10_000, 1.25)).toEqual({ playbackRate: 1.25 });
  });

  it("catches up or waits on small drifts", () => {
    expect(syncStep(10_000, 10_400).playbackRate).toBeCloseTo(1.05);
    expect(syncStep(10_400, 10_000).playbackRate).toBeCloseTo(0.95);
    expect(syncStep(10_000, 10_400).seekTo).toBeUndefined();
  });

  it("seeks on large drifts", () => {
    expect(syncStep(0, 42_000)).toEqual({ seekTo: 42, playbackRate: 1 });
    expect(syncStep(50_000, 42_000, 0.8)).toEqual({ seekTo: 42, playbackRate: 0.8 });
  });
});
