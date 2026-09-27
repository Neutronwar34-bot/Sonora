// Ma slot overrides (docs/themes/04-ma.md): an ensō brush circle for play and
// a 1 px progress line across the window with the time at the right.
import { createSignal, Show } from "solid-js";
import { t } from "../../i18n";
import { formatDuration } from "../../lib/format";
import type { SlotComponents, SlotProps } from "../contracts";

/** Open brush circle: the stroke thins toward both ends and leaves a gap. */
const ENSO =
  "M31.5 8.2 C 22 4.6 10.6 9.2 7.2 19.4 C 3.9 29.4 9.8 39.8 20.2 41.9 " +
  "C 30.3 43.9 40.4 37.4 41.6 27.2 C 42.4 20.7 39.6 14.8 35.2 11.2 " +
  "C 38.6 15.1 40.2 20.6 39.1 26.4 C 37.4 35.6 28.8 40.9 20.6 39.4 " +
  "C 11.7 37.8 6.8 29.1 9.5 20.4 C 12.3 11.4 21.9 6.9 31.5 8.2 Z";

function PlayButton(p: SlotProps["PlayButton"]) {
  return (
    <button
      type="button"
      data-ui="play-button"
      data-ma="enso"
      disabled={p.disabled}
      aria-label={p.label}
      onClick={p.onToggle}
    >
      <svg viewBox="0 0 48 48" width="40" height="40" aria-hidden="true">
        <path d={ENSO} fill="currentColor" />
        <Show when={p.playing} fallback={<circle cx="24" cy="24.5" r="2.6" fill="currentColor" />}>
          <path
            d="M21 19.5 v10 M27 19.5 v10"
            stroke="currentColor"
            stroke-width="1.6"
            stroke-linecap="round"
          />
        </Show>
      </svg>
    </button>
  );
}

function ProgressBar(p: SlotProps["ProgressBar"]) {
  const [drag, setDrag] = createSignal<number | null>(null);
  const value = () => drag() ?? p.positionMs;
  const fraction = () => Math.min(1, value() / Math.max(1, p.durationMs));
  return (
    <div data-ui="progress" data-ma="line">
      <div data-ma="track" aria-hidden="true">
        <div data-ma="fill" style={{ transform: `scaleX(${fraction()})` }} />
      </div>
      <input
        type="range"
        min={0}
        max={Math.max(1, p.durationMs)}
        step={1000}
        value={value()}
        aria-label={t("player.seek")}
        aria-valuetext={`${formatDuration(value())} / ${formatDuration(p.durationMs)}`}
        onInput={(e) => setDrag(Number(e.currentTarget.value))}
        onChange={(e) => {
          p.onSeek(Number(e.currentTarget.value));
          setDrag(null);
        }}
      />
      <span data-ui="time" aria-hidden="true">
        {formatDuration(value())} / {formatDuration(p.durationMs)}
      </span>
    </div>
  );
}

const slots: Partial<SlotComponents> = { PlayButton, ProgressBar };

export default slots;
