// Vaporwave slot overrides (docs/themes/09-vapor.md): full-width headings,
// a sunset scene with a moving perspective grid, a classical bust and palm
// trees (original SVG), VHS covers with a static chromatic offset, a chrome
// play button and a progress strip ridden by a pixel dolphin.
import { createSignal, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { baseSlots } from "../../components/base";
import { t } from "../../i18n";
import { formatDuration } from "../../lib/format";
import { imgUrl } from "../../lib/images";
import type { SlotComponents, SlotProps } from "../contracts";
import { toFullWidth } from "./fullwidth";

/** Full-width only for short headings: long titles stay readable. */
const WIDE_MAX = 32;

function PageTitle(p: SlotProps["PageTitle"]) {
  const wide = () => (p.text.length <= WIDE_MAX ? toFullWidth(p.text) : p.text);
  return (
    <Show
      when={p.decorative}
      fallback={
        <h1 data-ui="page-title" data-vapor="wide" aria-label={p.text}>
          <span aria-hidden="true">{wide()}</span>
        </h1>
      }
    >
      <p data-ui="page-title" data-vapor="wide" aria-hidden="true">
        {wide()}
      </p>
    </Show>
  );
}

function Bust() {
  // A simple classical head in profile, drawn for Sonora.
  return (
    <svg data-vapor="bust" viewBox="0 0 120 160" aria-hidden="true">
      <path
        d="M58 10c-22 0-36 16-36 38 0 10 3 17 2 24l-8 14c-2 4 1 6 5 6h6l-2 10c-1 6 3 10 9 10h10l2 18H30c-8 0-12 8-12 16v4h86v-4c0-10-6-16-14-16H74l-2-18c14-6 24-22 24-44 0-32-16-58-38-58z"
        fill="#d8d0e8"
        stroke="#fff6fd"
        stroke-width="1.5"
      />
      <path
        d="M44 22c8-8 24-10 34-2M40 34c10-8 30-8 40 2M50 60c4 3 8 3 11 0"
        fill="none"
        stroke="#9d8fc0"
        stroke-width="2"
        stroke-linecap="round"
      />
    </svg>
  );
}

function Palm(p: { flip?: boolean }) {
  return (
    <svg data-vapor="palm" data-flip={p.flip || undefined} viewBox="0 0 100 200" aria-hidden="true">
      <path d="M52 200c-4-50-2-100 6-140" fill="none" stroke="#1a0f33" stroke-width="6" />
      <path
        d="M58 60c-20-20-44-18-56-8 16-2 34 2 48 14M58 60c-4-26-22-40-40-42 14 8 26 20 32 40M58 60c10-24 30-34 48-30-16 4-30 14-40 32M58 60c22-10 40-4 42 10-12-8-28-8-40-2"
        fill="#1a0f33"
      />
    </svg>
  );
}

function DesktopBackdrop(p: SlotProps["DesktopBackdrop"]) {
  return (
    <div data-ui="desktop-backdrop" data-vapor="scene" data-slowed={p.slowed || undefined}>
      <div data-vapor="sky" />
      <div data-vapor="sun" />
      <div data-vapor="floor">
        <div data-vapor="grid" />
      </div>
      <Palm />
      <Palm flip />
      <Bust />
      <span data-vapor="kana" aria-hidden="true">
        ソノラ
      </span>
    </div>
  );
}

/** Large covers get VHS scanlines and a red/cyan offset; small ones stay clean. */
const VHS_MIN = 200;

function CoverArt(p: SlotProps["CoverArt"]) {
  return (
    <Show
      when={p.url && p.size >= VHS_MIN}
      fallback={<Dynamic component={baseSlots.CoverArt} url={p.url} size={p.size} alt={p.alt} />}
    >
      <div data-ui="cover" data-vapor="vhs" style={{ width: `${p.size}px`, height: `${p.size}px` }}>
        <img
          src={imgUrl(p.url, p.size)}
          alt={p.alt}
          width={p.size}
          height={p.size}
          decoding="async"
        />
        <img
          data-vapor="red"
          src={imgUrl(p.url, p.size)}
          alt=""
          aria-hidden="true"
          decoding="async"
        />
        <img
          data-vapor="cyan"
          src={imgUrl(p.url, p.size)}
          alt=""
          aria-hidden="true"
          decoding="async"
        />
      </div>
    </Show>
  );
}

function PlayButton(p: SlotProps["PlayButton"]) {
  return (
    <button
      type="button"
      data-ui="play-button"
      data-vapor="chrome"
      disabled={p.disabled}
      aria-label={p.label}
      onClick={p.onToggle}
    >
      <svg viewBox="0 0 40 40" width="40" height="40" aria-hidden="true">
        <defs>
          <linearGradient id="vapor-chrome" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stop-color="#ffffff" />
            <stop offset="0.45" stop-color="#c9c3dd" />
            <stop offset="0.5" stop-color="#6f5f9e" />
            <stop offset="1" stop-color="#f4eefe" />
          </linearGradient>
        </defs>
        <circle cx="20" cy="20" r="19" fill="#ff71ce" />
        <Show
          when={p.playing}
          fallback={<path d="M15 11 L30 20 L15 29 Z" fill="url(#vapor-chrome)" stroke="#2b1b4a" />}
        >
          <path d="M13 11h5v18h-5zM22 11h5v18h-5z" fill="url(#vapor-chrome)" stroke="#2b1b4a" />
        </Show>
      </svg>
    </button>
  );
}

function Dolphin() {
  // A tiny pixel dolphin (original), leaping to the right.
  return (
    <svg
      data-vapor="dolphin"
      viewBox="0 0 16 10"
      width="24"
      height="15"
      shape-rendering="crispEdges"
      aria-hidden="true"
    >
      <path
        d="M3 6h1v1H3zM4 5h2v1H4zM6 4h5v1H6zM5 5h8v1H5zM6 6h7v1H6zM8 3h1v1H8zM13 4h1v1h-1zM14 5h1v1h-1zM4 7h2v1H4zM11 7h1v1h-1z"
        fill="#01cdfe"
      />
      <path d="M11 5h1v1h-1z" fill="#2b1b4a" />
    </svg>
  );
}

function ProgressBar(p: SlotProps["ProgressBar"]) {
  const [drag, setDrag] = createSignal<number | null>(null);
  const value = () => drag() ?? p.positionMs;
  const pct = () => Math.min(100, (value() / Math.max(1, p.durationMs)) * 100);
  return (
    <div data-ui="progress" data-vapor="strip">
      <span data-ui="time">{formatDuration(value())}</span>
      <div data-vapor="track">
        <div data-vapor="fill" style={{ transform: `scaleX(${pct() / 100})` }} />
        <div data-vapor="rider" style={{ left: `${pct()}%` }}>
          <Dolphin />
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
      </div>
      <span data-ui="time">{formatDuration(p.durationMs)}</span>
    </div>
  );
}

const slots: Partial<SlotComponents> = {
  PageTitle,
  DesktopBackdrop,
  CoverArt,
  PlayButton,
  ProgressBar,
};

export default slots;
