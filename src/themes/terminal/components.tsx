// Terminal slot overrides (docs/themes/05-terminal.md): everything is text.
// Bracketed buttons, block-character bars sized to the space they get, ASCII
// covers and a two-channel meter.
import { createEffect, createResource, createSignal, on, onCleanup, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { baseSlots } from "../../components/base";
import { meterChar } from "../../hooks/levels";
import { t } from "../../i18n";
import { formatDuration } from "../../lib/format";
import { asciiUrl } from "../../lib/images";
import type { SlotComponents, SlotProps } from "../contracts";

const FULL = "█";
const EMPTY = "░";

/** `[████░░░░]` with `cells` characters inside the brackets. */
export function blockBar(fraction: number, cells: number): string {
  const n = Math.max(0, Math.floor(cells));
  const filled = Math.round(Math.min(1, Math.max(0, fraction)) * n);
  return `[${FULL.repeat(filled)}${EMPTY.repeat(n - filled)}]`;
}

/** How many monospace characters fit in `el` (width / width of "0"). */
function useCharsWide(): [(el: HTMLElement) => void, () => number] {
  const [chars, setChars] = createSignal(20);
  let observer: ResizeObserver | undefined;
  const ref = (el: HTMLElement) => {
    const probe = document.createElement("span");
    probe.textContent = "0000000000";
    probe.style.cssText = "position:absolute;visibility:hidden;white-space:pre";
    el.append(probe);
    const measure = () => {
      const ch = probe.getBoundingClientRect().width / 10 || 8;
      setChars(Math.floor(el.clientWidth / ch));
    };
    observer = new ResizeObserver(measure);
    observer.observe(el);
    measure();
  };
  onCleanup(() => observer?.disconnect());
  return [ref, chars];
}

function TextButton(p: {
  label: string;
  text: string;
  pressed?: boolean;
  disabled?: boolean;
  onClick: () => void;
  ui?: string;
}) {
  return (
    <button
      type="button"
      data-ui={p.ui ?? "button"}
      data-term="key"
      aria-label={p.label}
      aria-pressed={p.pressed}
      disabled={p.disabled}
      onClick={p.onClick}
    >
      {p.text}
    </button>
  );
}

function PlayButton(p: SlotProps["PlayButton"]) {
  return (
    <TextButton
      ui="play-button"
      label={p.label}
      text={t(p.playing ? "term.pause" : "term.play")}
      disabled={p.disabled}
      onClick={p.onToggle}
    />
  );
}

function TransportControls(p: SlotProps["TransportControls"]) {
  return (
    <div data-ui="transport">
      <TextButton
        label={t("player.previous")}
        text={t("term.previous")}
        disabled={!p.canPrevious}
        onClick={p.onPrevious}
      />
      <PlayButton
        playing={p.playing}
        label={p.playing ? t("player.pause") : t("player.play")}
        onToggle={p.onToggle}
      />
      <TextButton
        label={t("player.next")}
        text={t("term.next")}
        disabled={!p.canNext}
        onClick={p.onNext}
      />
    </div>
  );
}

function ShuffleButton(p: SlotProps["ShuffleButton"]) {
  return (
    <TextButton
      label={t("player.shuffle")}
      text={t("term.shuffle")}
      pressed={p.active}
      onClick={p.onToggle}
    />
  );
}

function RepeatButton(p: SlotProps["RepeatButton"]) {
  return (
    <TextButton
      label={t(
        p.mode === "one"
          ? "player.repeatOne"
          : p.mode === "all"
            ? "player.repeatAll"
            : "player.repeatOff",
      )}
      text={t("term.repeat", { mode: p.mode })}
      pressed={p.mode !== "off"}
      onClick={p.onCycle}
    />
  );
}

function LikeButton(p: SlotProps["LikeButton"]) {
  return (
    <TextButton
      ui="icon-button"
      label={t("player.like")}
      text={t(p.liked ? "term.like" : "term.unlike")}
      pressed={p.liked}
      onClick={p.onToggle}
    />
  );
}

function ProgressBar(p: SlotProps["ProgressBar"]) {
  const [drag, setDrag] = createSignal<number | null>(null);
  const [ref, chars] = useCharsWide();
  const value = () => drag() ?? p.positionMs;
  const time = () => `${formatDuration(value())}/${formatDuration(p.durationMs)}`;
  // Brackets, a space and the time take the rest of the line.
  const cells = () => Math.max(4, chars() - time().length - 3);
  return (
    <div data-ui="progress" data-term="bar" ref={ref}>
      <span data-term="cells" aria-hidden="true">
        {blockBar(value() / Math.max(1, p.durationMs), cells())}
      </span>
      <span data-ui="time" aria-hidden="true">
        {time()}
      </span>
      <input
        type="range"
        min={0}
        max={Math.max(1, p.durationMs)}
        step={5000}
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

function VolumeControl(p: SlotProps["VolumeControl"]) {
  const shown = () => (p.muted ? 0 : p.volume);
  return (
    <div data-ui="volume" data-term="volume">
      <TextButton
        ui="icon-button"
        label={p.muted ? t("player.unmute") : t("player.mute")}
        text={p.muted ? "[mute]" : "vol"}
        pressed={p.muted}
        onClick={p.onMute}
      />
      <span data-term="cells-wrap">
        <span data-term="cells" aria-hidden="true">
          {blockBar(shown(), 8)}
        </span>
        <input
          type="range"
          min={0}
          max={100}
          step={5}
          value={Math.round(p.volume * 100)}
          aria-label={t("player.volume")}
          onInput={(e) => p.onVolume(Number(e.currentTarget.value) / 100)}
        />
      </span>
    </div>
  );
}

/** Covers as ASCII art from the Rust side; one column per 8 CSS px. */
function CoverArt(p: SlotProps["CoverArt"]) {
  const cols = () => Math.max(8, Math.min(64, Math.round(p.size / 8)));
  // Art with a description is an image; without one it is decoration.
  const labelled = () =>
    p.alt ? { role: "img" as const, "aria-label": p.alt } : { "aria-hidden": true as const };
  // Font size so the grid fills the square: a monospace cell is ~0.6em wide.
  const cellStyle = () => ({
    width: `${p.size}px`,
    height: `${p.size}px`,
    "font-size": `${p.size / cols() / 0.6}px`,
    "line-height": `${p.size / Math.ceil(cols() / 2)}px`,
  });
  const [art] = createResource(
    () => (p.url ? asciiUrl(p.url, cols()) : null),
    async (url) => {
      const res = await fetch(url);
      return res.ok ? res.text() : null;
    },
  );
  return (
    <Show
      when={art()}
      fallback={
        <pre data-ui="cover" data-term="ascii" data-empty {...labelled()} style={cellStyle()}>
          {`${EMPTY.repeat(cols())}\n`.repeat(Math.ceil(cols() / 2))}
        </pre>
      }
    >
      {(text) => (
        <pre data-ui="cover" data-term="ascii" {...labelled()} style={cellStyle()}>
          {text()}
        </pre>
      )}
    </Show>
  );
}

/** Two channels, each with its last few readings as block characters. */
function LevelMeter(p: SlotProps["LevelMeter"]) {
  const SPAN = 6;
  const [hist, setHist] = createSignal<{ l: string[]; r: string[] }>({
    l: Array(SPAN).fill("▁"),
    r: Array(SPAN).fill("▁"),
  });
  createEffect(
    on([() => p.l, () => p.r], ([l, r]) =>
      setHist((h) => ({
        l: [...h.l.slice(1), meterChar(l)],
        r: [...h.r.slice(1), meterChar(r)],
      })),
    ),
  );
  return (
    <div data-ui="level-meter" data-term="meter" aria-hidden="true">
      <span>L{hist().l.join("")}</span>
      <span>R{hist().r.join("")}</span>
    </div>
  );
}

/** The base menu, with its items numbered: a digit picks that item. */
function ContextMenu(p: SlotProps["ContextMenu"]) {
  onMount(() => {
    const onDigit = (e: KeyboardEvent) => {
      if (!/^[1-9]$/.test(e.key)) return;
      const item = p.items[Number(e.key) - 1];
      if (!item || item.disabled) return;
      e.preventDefault();
      e.stopPropagation();
      p.onSelect(item.id);
      p.onClose();
    };
    window.addEventListener("keydown", onDigit, true);
    onCleanup(() => window.removeEventListener("keydown", onDigit, true));
  });
  return <Dynamic component={baseSlots.ContextMenu} {...p} />;
}

const slots: Partial<SlotComponents> = {
  PlayButton,
  TransportControls,
  ShuffleButton,
  RepeatButton,
  LikeButton,
  ProgressBar,
  VolumeControl,
  CoverArt,
  LevelMeter,
  ContextMenu,
};

export default slots;
