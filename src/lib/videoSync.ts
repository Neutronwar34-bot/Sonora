// Keeps the muted video of the video mode on the engine's audio position:
// small drifts are corrected by playing slightly faster or slower (no
// visible jump), large ones by seeking.

/** Drift tolerated without correction (docs/specs/ui-shell-and-views.md). */
export const TOLERANCE_MS = 150;
/** Beyond this a seek is cheaper than catching up. */
export const SEEK_MS = 1000;
const NUDGE = 0.05;

export interface SyncStep {
  /** Seek the video here (seconds), if set. */
  seekTo?: number;
  playbackRate: number;
}

export function syncStep(videoMs: number, audioMs: number, speed = 1): SyncStep {
  const drift = audioMs - videoMs;
  if (Math.abs(drift) > SEEK_MS) return { seekTo: audioMs / 1000, playbackRate: speed };
  if (Math.abs(drift) > TOLERANCE_MS) {
    return { playbackRate: speed * (drift > 0 ? 1 + NUDGE : 1 - NUDGE) };
  }
  return { playbackRate: speed };
}
