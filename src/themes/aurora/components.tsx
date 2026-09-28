// Aurora slot overrides (docs/themes/10-aurora.md): a sky made of the
// pre-blurred cover and a few pre-rendered color blobs that drift slowly;
// a new track fades in over the old sky (800 ms), which is then dropped. The
// drift stops when the window is hidden or has been out of focus for 60 s.
// Glass play button and a progress line in the cover's two main colors.
import { createEffect, createSignal, For, on, onCleanup, onMount, Show } from "solid-js";
import { t } from "../../i18n";
import { formatDuration } from "../../lib/format";
import { blobUrl, blurUrl } from "../../lib/images";
import type { SlotComponents, SlotProps } from "../contracts";

/** Blobs in the sky: few and small keep idle CPU low. */
const BLOBS = 3;
const FADE_MS = 800;
const IDLE_PAUSE_MS = 60_000;

interface Sky {
  id: number;
  cover: string | null;
  colors: string[];
}

function DesktopBackdrop(p: SlotProps["DesktopBackdrop"]) {
  const [skies, setSkies] = createSignal<Sky[]>([]);
  const [paused, setPaused] = createSignal(false);
  let seq = 0;
  let drop: ReturnType<typeof setTimeout> | undefined;

  createEffect(
    on([() => p.coverUrl, () => p.colors.join(",")], () => {
      const sky: Sky = { id: ++seq, cover: p.coverUrl, colors: p.colors.slice(0, BLOBS) };
      setSkies((list) => [...list.slice(-1), sky]);
      clearTimeout(drop);
      // Keep only the new sky once it has faded in.
      drop = setTimeout(() => setSkies((list) => list.slice(-1)), FADE_MS + 100);
    }),
  );

  onMount(() => {
    let idle: ReturnType<typeof setTimeout> | undefined;
    const onVisibility = () => setPaused(document.hidden);
    const onBlur = () => {
      clearTimeout(idle);
      idle = setTimeout(() => setPaused(true), IDLE_PAUSE_MS);
    };
    const onFocus = () => {
      clearTimeout(idle);
      setPaused(document.hidden);
    };
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("blur", onBlur);
    window.addEventListener("focus", onFocus);
    onCleanup(() => {
      clearTimeout(idle);
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("focus", onFocus);
    });
  });
  onCleanup(() => clearTimeout(drop));

  return (
    <div data-ui="desktop-backdrop" data-aurora="sky" data-paused={paused() || undefined}>
      <For each={skies()}>
        {(sky) => (
          <div data-aurora="layer">
            <Show when={blurUrl(sky.cover)}>
              {(src) => <img data-aurora="cover" src={src()} alt="" decoding="async" />}
            </Show>
            <For each={sky.colors}>
              {(hex, i) => (
                <img
                  data-aurora="blob"
                  data-n={i() + 1}
                  src={blobUrl(hex)}
                  alt=""
                  decoding="async"
                />
              )}
            </For>
          </div>
        )}
      </For>
    </div>
  );
}

function PlayButton(p: SlotProps["PlayButton"]) {
  return (
    <button
      type="button"
      data-ui="play-button"
      data-aurora="glass"
      disabled={p.disabled}
      aria-label={p.label}
      onClick={p.onToggle}
    >
      <svg viewBox="0 0 24 24" width="24" height="24" aria-hidden="true">
        <Show when={p.playing} fallback={<path d="M8 5.5v13l10.5-6.5z" fill="currentColor" />}>
          <path d="M7 5h3.5v14H7zM13.5 5H17v14h-3.5z" fill="currentColor" />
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
    <div data-ui="progress" data-aurora="line">
      <span data-ui="time">{formatDuration(value())}</span>
      <div data-aurora="track">
        <div data-aurora="fill" style={{ transform: `scaleX(${fraction()})` }} />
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

const slots: Partial<SlotComponents> = { DesktopBackdrop, PlayButton, ProgressBar };

export default slots;
