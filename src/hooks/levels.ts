// Output levels for themes that draw meters (manifest `wantsLevels`). The
// stream runs only while a component using it is mounted and the window is
// visible (docs/03-rendimiento.md).
import { createSignal, onCleanup, onMount } from "solid-js";
import { ipc, type Levels } from "../ipc";

const SILENT: Levels = { l: 0, r: 0 };

export function useLevels(): () => Levels {
  const [levels, setLevels] = createSignal<Levels>(SILENT);
  let on = false;
  const start = () => {
    if (on || document.hidden) return;
    on = true;
    void ipc.playerSubscribeLevels(setLevels).catch(() => {
      on = false;
    });
  };
  const stop = () => {
    if (!on) return;
    on = false;
    setLevels(SILENT);
    void ipc.playerUnsubscribeLevels().catch(() => undefined);
  };
  const onVisibility = () => (document.hidden ? stop() : start());
  onMount(() => {
    start();
    document.addEventListener("visibilitychange", onVisibility);
  });
  onCleanup(() => {
    document.removeEventListener("visibilitychange", onVisibility);
    stop();
  });
  return levels;
}

/** Characters for a bar meter, from silence to full. */
export const METER_BLOCKS = "▁▂▃▄▅▆▇█";

/** Level (RMS, 0–1) → one meter character, on a dB scale (−48 dB..0). */
export function meterChar(level: number): string {
  const db = 20 * Math.log10(Math.max(level, 1e-6));
  const t = Math.min(1, Math.max(0, (db + 48) / 48));
  const i = Math.round(t * (METER_BLOCKS.length - 1));
  return METER_BLOCKS[i] ?? "▁";
}
