// Brutal slot overrides: text buttons instead of icons and a thick progress
// bar with the time printed inside (docs/themes/02-brutal.md).
import { createSignal } from "solid-js";
import { t } from "../../i18n";
import { formatDuration } from "../../lib/format";
import type { SlotComponents, SlotProps } from "../contracts";

function PlayButton(p: SlotProps["PlayButton"]) {
  return (
    <button
      type="button"
      data-ui="play-button"
      data-brutal="text"
      disabled={p.disabled}
      aria-label={p.label}
      onClick={p.onToggle}
    >
      {t(p.playing ? "brutal.pause" : "brutal.play")}
    </button>
  );
}

function TransportControls(p: SlotProps["TransportControls"]) {
  return (
    <div data-ui="transport">
      <button
        type="button"
        data-ui="button"
        disabled={!p.canPrevious}
        aria-label={t("player.previous")}
        onClick={p.onPrevious}
      >
        {t("brutal.previous")}
      </button>
      <PlayButton
        playing={p.playing}
        label={p.playing ? t("player.pause") : t("player.play")}
        onToggle={p.onToggle}
      />
      <button
        type="button"
        data-ui="button"
        disabled={!p.canNext}
        aria-label={t("player.next")}
        onClick={p.onNext}
      >
        {t("brutal.next")}
      </button>
    </div>
  );
}

function ShuffleButton(p: SlotProps["ShuffleButton"]) {
  return (
    <button type="button" data-ui="button" aria-pressed={p.active} onClick={p.onToggle}>
      {t("brutal.shuffle")}
    </button>
  );
}

function RepeatButton(p: SlotProps["RepeatButton"]) {
  return (
    <button
      type="button"
      data-ui="button"
      data-mode={p.mode}
      aria-pressed={p.mode !== "off"}
      aria-label={t(
        p.mode === "one"
          ? "player.repeatOne"
          : p.mode === "all"
            ? "player.repeatAll"
            : "player.repeatOff",
      )}
      onClick={p.onCycle}
    >
      {p.mode === "one" ? t("brutal.repeatOne") : t("brutal.repeat")}
    </button>
  );
}

function ProgressBar(p: SlotProps["ProgressBar"]) {
  const [drag, setDrag] = createSignal<number | null>(null);
  const value = () => drag() ?? p.positionMs;
  const pct = () => (value() / Math.max(1, p.durationMs)) * 100;
  return (
    <div data-ui="progress" data-brutal="bar">
      <div data-ui="progress-fill" style={{ transform: `scaleX(${pct() / 100})` }} />
      <span data-ui="progress-time" aria-hidden="true">
        {formatDuration(value())} / {formatDuration(p.durationMs)}
      </span>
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
    </div>
  );
}

const slots: Partial<SlotComponents> = {
  PlayButton,
  TransportControls,
  ShuffleButton,
  RepeatButton,
  ProgressBar,
};

export default slots;
