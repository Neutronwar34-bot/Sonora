// Brief row stamp after liking or downloading a track. Themes decide whether
// to show it (Brutal's "GUARDADO" stamp); the base keeps it hidden.
import { createSignal } from "solid-js";
import type { MessageKey } from "../i18n";

export interface Stamp {
  trackId: string;
  label: MessageKey;
  /** Increments so the same track can be stamped twice in a row. */
  seq: number;
}

const DURATION_MS = 700;
const [stamp, setStamp] = createSignal<Stamp | null>(null);
let seq = 0;
let timer: ReturnType<typeof setTimeout> | undefined;

export { stamp };

export function showStamp(trackId: string, kind: "saved" | "downloaded") {
  clearTimeout(timer);
  setStamp({ trackId, label: kind === "saved" ? "stamp.saved" : "stamp.downloaded", seq: ++seq });
  timer = setTimeout(() => setStamp(null), DURATION_MS);
}
