// Punk Zine slot overrides (docs/themes/03-punk.md): ransom-note titles, a
// hand-drawn star for play, a masking-tape progress bar with a highlighter
// fill, duotone covers (the playing one stays in color) and tilted cards.
import { createSignal, For, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { baseSlots } from "../../components/base";
import { t } from "../../i18n";
import { formatDuration } from "../../lib/format";
import { duotoneUrl, imgUrl } from "../../lib/images";
import { player } from "../../stores/player";
import type { SlotComponents, SlotProps } from "../contracts";

const INK = "141414";
const PINK = "FF3EA5";
/** Longer titles are set in plain Anton: a ransom note that long is unreadable. */
const RANSOM_MAX = 40;
const PAPERS = ["white", "black", "pink", "none"] as const;

/** FNV-1a: stable per text, so a title looks the same on every render. */
export function fnv(text: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  // Final mix (Murmur3 fmix32): FNV's low bits barely change, and we use them.
  h ^= h >>> 16;
  h = Math.imul(h, 0x85ebca6b);
  h ^= h >>> 13;
  h = Math.imul(h, 0xc2b2ae35);
  h ^= h >>> 16;
  return h >>> 0;
}

export interface RansomLetter {
  char: string;
  font: number;
  paper: (typeof PAPERS)[number];
  rotate: number;
}

/** Cut-out letters for a title: font 1–4, paper and a −6°…6° tilt per letter. */
export function ransom(text: string): RansomLetter[] {
  return [...text].map((char, i) => {
    const h = fnv(`${text}\u0000${i}`);
    return {
      char,
      font: (h % 4) + 1,
      paper: PAPERS[(h >>> 4) % PAPERS.length] ?? "none",
      rotate: ((h >>> 8) % 13) - 6,
    };
  });
}

/** Card tilt between −2° and 2°, fixed per item. */
export function tilt(id: string): number {
  return ((fnv(id) % 41) - 20) / 10;
}

function PageTitle(p: SlotProps["PageTitle"]) {
  const letters = () => (p.text.length <= RANSOM_MAX ? ransom(p.text) : null);
  const body = () => (
    <Show when={letters()} fallback={p.text}>
      {(list) => (
        <For each={list()}>
          {(l) =>
            l.char === " " ? (
              <span data-punk="gap"> </span>
            ) : (
              <span
                data-punk="letter"
                data-font={l.font}
                data-paper={l.paper}
                style={{ transform: `rotate(${l.rotate}deg)` }}
              >
                {l.char}
              </span>
            )
          }
        </For>
      )}
    </Show>
  );
  // The letters are decoration: screen readers get the real text.
  return (
    <Show
      when={p.decorative}
      fallback={
        <h1 data-ui="page-title" data-punk="ransom" aria-label={p.text}>
          <span data-punk="letters" aria-hidden="true">
            {body()}
          </span>
        </h1>
      }
    >
      <p data-ui="page-title" data-punk="ransom" aria-hidden="true">
        {body()}
      </p>
    </Show>
  );
}

function Star(p: { playing: boolean }) {
  return (
    <svg viewBox="0 0 48 48" width="48" height="48" aria-hidden="true" data-punk="star">
      {/* Slightly uneven points, like it was drawn with a marker. */}
      <path
        d="M24 3 L29.5 17.5 L45 17 L32.5 27 L37.5 43 L24 33.5 L10 44 L15 27.5 L2.5 18 L18.5 17.8 Z"
        fill="var(--accent)"
        stroke="var(--fg)"
        stroke-width="2.5"
        stroke-linejoin="round"
      />
      <Show when={p.playing} fallback={<path d="M20 18 L31 25 L20 32 Z" fill="var(--fg)" />}>
        <path d="M18.5 18 h4 v14 h-4 Z M25.5 18 h4 v14 h-4 Z" fill="var(--fg)" />
      </Show>
    </svg>
  );
}

function PlayButton(p: SlotProps["PlayButton"]) {
  return (
    <button
      type="button"
      data-ui="play-button"
      data-punk="star"
      disabled={p.disabled}
      aria-label={p.label}
      onClick={p.onToggle}
    >
      <Star playing={p.playing} />
    </button>
  );
}

function ProgressBar(p: SlotProps["ProgressBar"]) {
  const [drag, setDrag] = createSignal<number | null>(null);
  const value = () => drag() ?? p.positionMs;
  const fraction = () => Math.min(1, value() / Math.max(1, p.durationMs));
  return (
    <div data-ui="progress" data-punk="tape">
      <span data-ui="time">{formatDuration(value())}</span>
      <div data-punk="tape-strip">
        <div data-punk="highlighter" style={{ transform: `scaleX(${fraction()})` }} />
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

function CoverArt(p: SlotProps["CoverArt"]) {
  // The playing track's cover keeps its colors; every other one is printed
  // in ink and pink.
  const src = (url: string) =>
    player.value?.current?.track.thumbnail?.url === url
      ? imgUrl(url, p.size)
      : duotoneUrl(url, p.size, INK, PINK);
  return (
    <Show
      when={p.url}
      fallback={
        <div data-ui="cover" data-empty style={{ width: `${p.size}px`, height: `${p.size}px` }} />
      }
    >
      {(url) => (
        <img
          data-ui="cover"
          src={src(url())}
          alt={p.alt}
          width={p.size}
          height={p.size}
          loading="lazy"
          decoding="async"
        />
      )}
    </Show>
  );
}

function Tilted(p: { id: string; children: unknown }) {
  return (
    <div data-punk="tilt" style={{ "--tilt": `${tilt(p.id)}deg` }}>
      {p.children as never}
    </div>
  );
}

const AlbumCard = (p: SlotProps["AlbumCard"]) => (
  <Tilted id={p.id}>
    <Dynamic component={baseSlots.AlbumCard} {...p} />
  </Tilted>
);
const PlaylistCard = (p: SlotProps["PlaylistCard"]) => (
  <Tilted id={p.id}>
    <Dynamic component={baseSlots.PlaylistCard} {...p} />
  </Tilted>
);
const ArtistCard = (p: SlotProps["ArtistCard"]) => (
  <Tilted id={p.id}>
    <Dynamic component={baseSlots.ArtistCard} {...p} />
  </Tilted>
);

const slots: Partial<SlotComponents> = {
  PageTitle,
  PlayButton,
  ProgressBar,
  CoverArt,
  AlbumCard,
  PlaylistCard,
  ArtistCard,
};

export default slots;
