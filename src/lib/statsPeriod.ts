// Periods of the stats view as `[from, to)` ranges in Unix seconds.

export type Period = "week" | "month" | "year" | "all";

export const PERIODS: Period[] = ["week", "month", "year", "all"];

const DAY = 86_400;

/** The range of `period` ending at `now` (local time for "this year"). */
export function periodRange(period: Period, now: Date = new Date()): { from: number; to: number } {
  const nowSec = Math.floor(now.getTime() / 1000);
  // A minute of margin so the play being written right now is counted.
  const to = nowSec + 60;
  switch (period) {
    case "week":
      return { from: nowSec - 7 * DAY, to };
    case "month":
      return { from: nowSec - 30 * DAY, to };
    case "year":
      return { from: Math.floor(new Date(now.getFullYear(), 0, 1).getTime() / 1000), to };
    case "all":
      return { from: 0, to };
  }
}

/** Minutes east of UTC of the local time zone at `now`. */
export function localOffsetMinutes(now: Date = new Date()): number {
  return -now.getTimezoneOffset();
}

/** Index of the largest value, or null when every value is zero. */
export function peakIndex(values: number[]): number | null {
  let best: number | null = null;
  values.forEach((v, i) => {
    if (v > 0 && (best === null || v > (values[best] ?? 0))) best = i;
  });
  return best;
}
