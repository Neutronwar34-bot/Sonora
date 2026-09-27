// Swiss slot overrides (docs/themes/07-swiss.md): album, artist and playlist
// pages as posters in one of four compositions (fixed per id), a black square
// play button that turns red, and a 6 px red progress line.
import { createSignal, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../../i18n";
import { formatDuration } from "../../lib/format";
import type { SlotComponents, SlotProps } from "../contracts";
import { slot } from "../registry";

/** FNV-1a with a final mix, so a page always gets the same poster. */
function fnv(text: string): number {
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

/** Composition 1–4 for a page id. */
export function posterFor(id: string): 1 | 2 | 3 | 4 {
  return ((fnv(id) % 4) + 1) as 1 | 2 | 3 | 4;
}

/** Splits a title into a big first line and a smaller rest (composition 4). */
export function splitTitle(title: string): [string, string] {
  const words = title.trim().split(/\s+/);
  if (words.length < 2) return [title, ""];
  const cut = Math.ceil(words.length / 2);
  return [words.slice(0, cut).join(" "), words.slice(cut).join(" ")];
}

function PageHeader(p: SlotProps["PageHeader"]) {
  const poster = () => posterFor(p.id ?? `${p.kind}:${p.title}`);
  const lines = () => splitTitle(p.title);
  const length = () => (p.title.length > 24 ? "long" : p.title.length > 12 ? "medium" : "short");
  return (
    <header data-ui="page-header" data-kind={p.kind} data-poster={poster()} data-length={length()}>
      <div data-ui="page-cover" data-round={p.kind === "artist" || undefined}>
        <Dynamic
          component={slot("CoverArt")}
          url={p.thumbUrl}
          size={poster() === 3 ? 512 : 256}
          alt=""
        />
      </div>
      <div data-ui="page-info">
        <Show
          when={poster() === 4 && lines()[1]}
          fallback={<Dynamic component={slot("PageTitle")} text={p.title} />}
        >
          <h1 data-ui="page-title" data-swiss="split">
            <span>{lines()[0]}</span>
            <span>{lines()[1]}</span>
          </h1>
        </Show>
        <Show when={p.meta}>
          <p data-ui="page-meta">{p.meta}</p>
        </Show>
        <p data-ui="page-subtitle">{p.subtitle}</p>
        <div data-ui="page-actions">{p.children}</div>
      </div>
    </header>
  );
}

function PlayButton(p: SlotProps["PlayButton"]) {
  return (
    <button
      type="button"
      data-ui="play-button"
      data-swiss="square"
      data-playing={p.playing || undefined}
      disabled={p.disabled}
      aria-label={p.label}
      onClick={p.onToggle}
    >
      <svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true">
        <Show when={p.playing} fallback={<path d="M7 4 L20 12 L7 20 Z" fill="currentColor" />}>
          <path d="M6 4 h4 v16 h-4 Z M14 4 h4 v16 h-4 Z" fill="currentColor" />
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
    <div data-ui="progress" data-swiss="line">
      <span data-ui="time">{formatDuration(value())}</span>
      <div data-swiss="track">
        <div data-swiss="fill" style={{ transform: `scaleX(${fraction()})` }} />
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

const slots: Partial<SlotComponents> = { PageHeader, PlayButton, ProgressBar };

export default slots;
