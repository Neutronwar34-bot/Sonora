// Hi-Fi slot overrides (docs/themes/06-hifi.md): a turntable whose arm follows
// the track, a segment display with a marquee, needle VU meters with ballistics,
// a volume knob, piano-key transport and a cassette deck for the mini player.
// Only transforms animate.
import { createEffect, createSignal, on, onCleanup, onMount, Show } from "solid-js";
import { t } from "../../i18n";
import { imgUrl } from "../../lib/images";
import type { SlotComponents, SlotProps } from "../contracts";

// ------------------------------------------------------------------ turntable

/** Arm angle: 0° at rest, 20° at the edge of the record, 28° at the label. */
export function armAngle(progress: number): number {
  return 20 + 8 * Math.min(1, Math.max(0, progress));
}

type ArmPhase = "rest" | "drop" | "track";

function Turntable(p: SlotProps["Turntable"]) {
  const [phase, setPhase] = createSignal<ArmPhase>("rest");
  let timer: ReturnType<typeof setTimeout> | undefined;
  // New track: the arm goes back to rest, then drops onto the edge (700 ms).
  createEffect(
    on(
      () => p.trackId,
      (id) => {
        clearTimeout(timer);
        setPhase("rest");
        if (!id) return;
        requestAnimationFrame(() =>
          requestAnimationFrame(() => {
            setPhase("drop");
            timer = setTimeout(() => setPhase("track"), 700);
          }),
        );
      },
    ),
  );
  onCleanup(() => clearTimeout(timer));
  const angle = () => (phase() === "rest" ? 0 : armAngle(p.progress));
  return (
    <div data-ui="turntable" data-hifi="deck" data-playing={p.playing || undefined}>
      <div data-hifi="platter" aria-hidden="true">
        <svg viewBox="0 0 200 200" data-hifi="record" aria-hidden="true">
          <circle cx="100" cy="100" r="98" fill="#111" />
          {Array.from({ length: 14 }, (_, i) => (
            <circle
              cx="100"
              cy="100"
              r={44 + i * 3.8}
              fill="none"
              stroke="rgb(255 255 255 / 0.07)"
              stroke-width="0.6"
            />
          ))}
          <path
            d="M100 2 A98 98 0 0 1 198 100"
            fill="none"
            stroke="rgb(255 255 255 / 0.12)"
            stroke-width="2"
          />
        </svg>
        <div data-hifi="label">
          <Show when={p.coverUrl}>{(url) => <img src={imgUrl(url(), 96)} alt="" />}</Show>
          <span data-hifi="spindle" />
        </div>
      </div>
      <div
        data-hifi="arm"
        data-phase={phase()}
        style={{ "--arm": `${angle()}deg` }}
        aria-hidden="true"
      >
        <svg viewBox="0 0 60 200" aria-hidden="true">
          <circle cx="30" cy="22" r="16" fill="#8d9093" stroke="#555" />
          <circle cx="30" cy="22" r="6" fill="#333" />
          <path
            d="M30 22 L30 150 L20 176"
            fill="none"
            stroke="#d6d8da"
            stroke-width="5"
            stroke-linecap="round"
          />
          <rect
            x="11"
            y="170"
            width="16"
            height="22"
            rx="2"
            fill="#2a2a2a"
            transform="rotate(20 19 181)"
          />
        </svg>
      </div>
    </div>
  );
}

// -------------------------------------------------------------------- display

function pad2(n: number): string {
  return String(n).padStart(2, "0");
}

/** "mm:ss" (minutes over 99 are capped), for the segment display. */
export function segmentTime(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${pad2(Math.min(99, Math.floor(s / 60)))}:${pad2(s % 60)}`;
}

function DeckDisplay(p: SlotProps["DeckDisplay"]) {
  let box: HTMLDivElement | undefined;
  let text: HTMLSpanElement | undefined;
  const [shift, setShift] = createSignal(0);
  const measure = () => {
    if (!box || !text) return;
    setShift(Math.max(0, text.scrollWidth - box.clientWidth));
  };
  onMount(() => {
    const ro = new ResizeObserver(measure);
    if (box) ro.observe(box);
    onCleanup(() => ro.disconnect());
  });
  createEffect(on([() => p.title, () => p.artists], () => requestAnimationFrame(measure)));
  const line = () => (p.title ? `${p.title} — ${p.artists}` : t("player.nothing"));
  return (
    <div data-ui="deck-display" data-hifi="display">
      <div data-hifi="readouts">
        <span
          data-hifi="segments"
          role="img"
          aria-label={`${segmentTime(p.positionMs)} / ${segmentTime(p.durationMs)}`}
        >
          <span data-hifi="ghost" aria-hidden="true">
            88:88
          </span>
          <span aria-hidden="true">{segmentTime(p.positionMs)}</span>
        </span>
        <span data-hifi="caption">{t("hifi.time")}</span>
        <span
          data-hifi="segments"
          data-small
          role="img"
          aria-label={t("hifi.volumeValue", { value: p.volume })}
        >
          <span data-hifi="ghost" aria-hidden="true">
            888
          </span>
          <span aria-hidden="true">{String(p.volume).padStart(3, "!")}</span>
        </span>
        <span data-hifi="caption">{t("hifi.volume")}</span>
      </div>
      <div data-hifi="marquee" ref={box}>
        <span
          ref={text}
          data-overflow={shift() > 0 || undefined}
          style={{ "--shift": `${-shift()}px` }}
        >
          {line()}
        </span>
      </div>
    </div>
  );
}

// ------------------------------------------------------------------ VU meters

/** dBFS read as 0 VU. Studio meters use −18, but mastered music sits so
 *  close to full scale that the needles would stay pinned; −10 keeps them moving. */
export const VU_REFERENCE_DBFS = -10;

/** RMS (0–1) → VU, clamped to the printed −20…+3 scale. */
export function toVu(rms: number): number {
  const db = 20 * Math.log10(Math.max(rms, 1e-6));
  return Math.min(3, Math.max(-20, db - VU_REFERENCE_DBFS));
}

/** Needle angle for a VU value: the scale follows voltage, like a real meter. */
export function needleAngle(vu: number): number {
  const lo = 10 ** (-20 / 20);
  const hi = 10 ** (3 / 20);
  const t = (10 ** (vu / 20) - lo) / (hi - lo);
  return -48 + Math.min(1, Math.max(0, t)) * 96;
}

/** ~300 ms integration, up and down, like the needle's mechanics. */
const INTEGRATION_MS = 300;

function Needle(p: { rms: number; label: string }) {
  const [vu, setVu] = createSignal(-20);
  let last = performance.now();
  createEffect(
    on(
      () => p.rms,
      (rms) => {
        const now = performance.now();
        const k = 1 - Math.exp(-(now - last) / INTEGRATION_MS);
        last = now;
        setVu((v) => v + (toVu(rms) - v) * k);
      },
    ),
  );
  return (
    <div data-hifi="vu">
      <svg viewBox="0 0 120 70" aria-hidden="true" data-hifi="vu-scale">
        <path d="M14 58 A58 58 0 0 1 106 58" fill="none" stroke="#2a2118" stroke-width="1.2" />
        <path d="M84 24 A58 58 0 0 1 106 58" fill="none" stroke="#b3261e" stroke-width="3" />
        <text x="12" y="20">
          -20
        </text>
        <text x="50" y="12">
          0
        </text>
        <text x="98" y="20">
          +3
        </text>
        <text x="54" y="46" data-hifi="vu-mark">
          VU
        </text>
      </svg>
      <span data-hifi="needle" style={{ transform: `rotate(${needleAngle(vu())}deg)` }} />
      <span data-hifi="caption">{p.label}</span>
    </div>
  );
}

function LevelMeter(p: SlotProps["LevelMeter"]) {
  return (
    <div data-ui="level-meter" data-hifi="meters" aria-hidden="true">
      <Needle rms={p.l} label="L" />
      <Needle rms={p.r} label="R" />
    </div>
  );
}

// ---------------------------------------------------------------------- knobs

/** Pixels of vertical drag for the full range. */
const KNOB_TRAVEL = 160;

function VolumeControl(p: SlotProps["VolumeControl"]) {
  const value = () => Math.round((p.muted ? 0 : p.volume) * 100);
  const set = (v: number) => p.onVolume(Math.min(1, Math.max(0, v)));
  let drag: { y: number; v: number } | null = null;
  return (
    <div data-ui="volume" data-hifi="knob-wrap">
      <div
        role="slider"
        tabIndex={0}
        data-hifi="knob"
        aria-label={t("player.volume")}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={value()}
        aria-valuetext={`${value()} %`}
        style={{ "--turn": `${-135 + value() * 2.7}deg` }}
        onPointerDown={(e) => {
          drag = { y: e.clientY, v: p.volume };
          e.currentTarget.setPointerCapture(e.pointerId);
        }}
        onPointerMove={(e) => {
          if (drag) set(drag.v + (drag.y - e.clientY) / KNOB_TRAVEL);
        }}
        onPointerUp={() => {
          drag = null;
        }}
        onWheel={(e) => {
          e.preventDefault();
          set(p.volume + (e.deltaY < 0 ? 0.05 : -0.05));
        }}
        onKeyDown={(e) => {
          const step = { ArrowUp: 0.05, ArrowRight: 0.05, ArrowDown: -0.05, ArrowLeft: -0.05 }[
            e.key
          ];
          if (step != null) {
            e.preventDefault();
            set(p.volume + step);
          } else if (e.key === "Home" || e.key === "End") {
            e.preventDefault();
            set(e.key === "Home" ? 0 : 1);
          }
        }}
      >
        <span data-hifi="knob-cap" />
      </div>
      <button
        type="button"
        data-ui="button"
        data-hifi="key"
        data-small
        aria-pressed={p.muted}
        onClick={p.onMute}
      >
        {t("hifi.mute")}
      </button>
      <span data-hifi="caption">{t("hifi.volume")}</span>
    </div>
  );
}

// ------------------------------------------------------------------ transport

function Key(p: {
  label: string;
  text: string;
  pressed?: boolean;
  disabled?: boolean;
  ui?: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      data-ui={p.ui ?? "button"}
      data-hifi="key"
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
  // The play key stays latched down while the music plays.
  return (
    <Key
      ui="play-button"
      label={p.label}
      text={p.playing ? "❚❚" : "▶"}
      pressed={p.playing}
      disabled={p.disabled}
      onClick={p.onToggle}
    />
  );
}

function TransportControls(p: SlotProps["TransportControls"]) {
  return (
    <div data-ui="transport" data-hifi="keys">
      <Key
        label={t("player.previous")}
        text="◀◀"
        disabled={!p.canPrevious}
        onClick={p.onPrevious}
      />
      <PlayButton
        playing={p.playing}
        label={p.playing ? t("player.pause") : t("player.play")}
        onToggle={p.onToggle}
      />
      <Key label={t("player.next")} text="▶▶" disabled={!p.canNext} onClick={p.onNext} />
    </div>
  );
}

function ShuffleButton(p: SlotProps["ShuffleButton"]) {
  return (
    <Key
      label={t("player.shuffle")}
      text={t("hifi.shuffle")}
      pressed={p.active}
      onClick={p.onToggle}
    />
  );
}

function RepeatButton(p: SlotProps["RepeatButton"]) {
  return (
    <Key
      label={t(
        p.mode === "one"
          ? "player.repeatOne"
          : p.mode === "all"
            ? "player.repeatAll"
            : "player.repeatOff",
      )}
      text={p.mode === "one" ? t("hifi.repeatOne") : t("hifi.repeat")}
      pressed={p.mode !== "off"}
      onClick={p.onCycle}
    />
  );
}

// ---------------------------------------------------------------- mini player

function Reel() {
  return (
    <svg viewBox="0 0 40 40" data-hifi="reel" aria-hidden="true">
      <circle cx="20" cy="20" r="18" fill="#2b2622" />
      <circle cx="20" cy="20" r="7" fill="#e9e2d2" />
      {[0, 60, 120, 180, 240, 300].map((a) => (
        <rect x="19" y="13" width="2" height="4" fill="#2b2622" transform={`rotate(${a} 20 20)`} />
      ))}
    </svg>
  );
}

function MiniPlayer(p: SlotProps["MiniPlayer"]) {
  return (
    <div
      data-ui="mini-player"
      data-hifi="cassette"
      data-playing={p.playing || undefined}
      data-tauri-drag-region
    >
      <div data-hifi="tape" data-tauri-drag-region>
        <Reel />
        <span data-hifi="tape-label" data-tauri-drag-region>
          {p.track?.title ?? t("player.nothing")}
        </span>
        <Reel />
      </div>
      <div data-ui="mini-body" data-tauri-drag-region>
        <div data-ui="mini-info" data-tauri-drag-region>
          <span data-ui="track-artists">
            {p.track ? p.track.artists.map((a) => a.name).join(", ") : ""}
          </span>
        </div>
        {p.children}
      </div>
    </div>
  );
}

const slots: Partial<SlotComponents> = {
  Turntable,
  DeckDisplay,
  LevelMeter,
  VolumeControl,
  PlayButton,
  TransportControls,
  ShuffleButton,
  RepeatButton,
  MiniPlayer,
};

export default slots;
