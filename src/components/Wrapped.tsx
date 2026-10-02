// The Wrapped (T5.30), told like stories: progress bars on top, each card
// advancing by itself (holding pauses, a tap on the left goes back, on the
// right forward), a lively moving gradient that changes color per card, and
// text that arrives in steps — the big number counts up. Each card can still
// be saved as a PNG drawn with the theme's colors and fonts.
import { createEffect, createSignal, For, on, onCleanup, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { ipc } from "../ipc";
import type { CardImage } from "../lib/wrappedImage";
import { renderCard } from "../lib/wrappedImage";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";
import { Icon } from "./Icon";

export interface WrappedProps {
  open: boolean;
  cards: CardImage[];
  onClose: () => void;
}

/** How long each card stays before the next one. */
const CARD_MS = 6500;

/** Background palettes, one per card in turn (Spotify-like bold gradients). */
const PALETTES = [
  ["#ff4d8d", "#ffb84d", "#7a3cff"],
  ["#1ed760", "#0b8f87", "#d1ff4d"],
  ["#4d7cff", "#ff4df0", "#00e1ff"],
  ["#ff6a3d", "#ffd23d", "#ff3d77"],
  ["#9b5cff", "#3dffd8", "#5c6bff"],
  ["#00c2a8", "#ff8a3d", "#ff3dc8"],
];

/** "1.234 minutos" → counts 0 → 1234 and keeps the rest of the text. */
function CountUp(p: { value: string }) {
  const match = /^([\d.,\s]+)(.*)$/.exec(p.value.trim());
  const target = match ? Number(match[1].replace(/[^\d]/g, "")) : Number.NaN;
  const rest = match ? match[2] : "";
  const [n, setN] = createSignal(0);
  if (Number.isFinite(target) && target > 0) {
    const started = performance.now();
    const step = (now: number) => {
      const k = Math.min(1, (now - started) / 1200);
      const eased = 1 - (1 - k) ** 3;
      setN(Math.round(target * eased));
      if (k < 1) raf = requestAnimationFrame(step);
    };
    let raf = requestAnimationFrame(step);
    onCleanup(() => cancelAnimationFrame(raf));
  }
  return (
    <Show when={Number.isFinite(target) && target > 0} fallback={p.value}>
      {n().toLocaleString()}
      {rest}
    </Show>
  );
}

export default function Wrapped(p: WrappedProps) {
  let ref: HTMLDialogElement | undefined;
  const [index, setIndex] = createSignal(0);
  const [saving, setSaving] = createSignal(false);
  const [paused, setPaused] = createSignal(false);
  const [progress, setProgress] = createSignal(0);
  const card = () => p.cards[index()];
  const go = (delta: number) => {
    const next = index() + delta;
    if (next >= p.cards.length) {
      setProgress(1);
      setPaused(true);
      return;
    }
    setIndex(Math.max(0, next));
    setProgress(0);
  };

  createEffect(() => {
    if (!ref) return;
    if (p.open && !ref.open) {
      setIndex(0);
      setProgress(0);
      setPaused(false);
      ref.showModal();
    }
    if (!p.open && ref.open) ref.close();
  });
  onCleanup(() => ref?.close());

  // The clock of the current card (frame by frame while open and not held).
  let raf = 0;
  let last = 0;
  const tick = (now: number) => {
    if (last && !paused() && !document.hidden) {
      const next = progress() + (now - last) / CARD_MS;
      if (next >= 1) go(1);
      else setProgress(next);
    }
    last = now;
    raf = requestAnimationFrame(tick);
  };
  createEffect(
    on(
      () => p.open,
      (open) => {
        cancelAnimationFrame(raf);
        last = 0;
        if (open) raf = requestAnimationFrame(tick);
      },
    ),
  );
  onCleanup(() => cancelAnimationFrame(raf));

  const save = async () => {
    const c = card();
    if (!c || saving()) return;
    setSaving(true);
    setPaused(true);
    try {
      const data = await renderCard(c);
      const path = await ipc.savePng(`Sonora Wrapped ${index() + 1}`, data);
      if (path) showToast(t("stats.wrapped.saved"), "success");
    } catch {
      showToast(t("errors.saveFailed"), "error");
    } finally {
      setSaving(false);
    }
  };

  const palette = () => PALETTES[index() % PALETTES.length] ?? PALETTES[0];

  return (
    <dialog
      ref={ref}
      data-ui="wrapped"
      aria-label={t("stats.wrapped.title")}
      style={{
        "--w1": palette()[0],
        "--w2": palette()[1],
        "--w3": palette()[2],
      }}
      onCancel={(e) => {
        e.preventDefault();
        p.onClose();
      }}
      onKeyDown={(e) => {
        if (e.key === "ArrowRight") go(1);
        else if (e.key === "ArrowLeft") go(-1);
        else if (e.key === " ") setPaused((v) => !v);
      }}
    >
      <div data-ui="wrapped-bg" aria-hidden="true">
        <span />
        <span />
        <span />
      </div>

      <div data-ui="wrapped-bars" aria-hidden="true">
        <For each={p.cards}>
          {(_, i) => (
            <span data-ui="wrapped-bar">
              <span
                style={{
                  transform: `scaleX(${i() < index() ? 1 : i() === index() ? progress() : 0})`,
                }}
              />
            </span>
          )}
        </For>
      </div>

      <div data-ui="wrapped-top">
        <span data-ui="wrapped-brand">Sonora Wrapped</span>
        <button
          type="button"
          data-ui="icon-button"
          aria-label={t("common.close")}
          title={t("common.close")}
          onClick={() => p.onClose()}
        >
          <Icon name="close" size={22} />
        </button>
      </div>

      {/* Tap zones: back on the left third, forward on the rest; holding pauses. */}
      <div
        data-ui="wrapped-stage"
        aria-live="polite"
        onPointerDown={() => setPaused(true)}
        onPointerUp={(e) => {
          setPaused(false);
          const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
          go(e.clientX - r.left < r.width / 3 ? -1 : 1);
        }}
        onPointerLeave={() => setPaused(false)}
      >
        <Show when={card()} keyed>
          {(c) => (
            <article data-ui="wrapped-story">
              <p data-ui="wrapped-eyebrow" style={{ "--d": 0 }}>
                {c.eyebrow}
              </p>
              <h2 data-ui="wrapped-title" style={{ "--d": 1 }}>
                {c.title}
              </h2>
              <p data-ui="wrapped-value" style={{ "--d": 2 }}>
                <CountUp value={c.value} />
              </p>
              <Show when={c.lines.length > 0}>
                <ol data-ui="wrapped-lines">
                  <For each={c.lines}>
                    {(line, i) => (
                      <li style={{ "--d": 3 + i() }}>
                        <span data-ui="wrapped-rank">{i() + 1}</span>
                        {line}
                      </li>
                    )}
                  </For>
                </ol>
              </Show>
            </article>
          )}
        </Show>
      </div>

      <div data-ui="wrapped-controls">
        <button
          type="button"
          data-ui="icon-button"
          aria-label={t("stats.wrapped.prev")}
          title={t("stats.wrapped.prev")}
          disabled={index() === 0}
          onClick={() => go(-1)}
        >
          <Icon name="previous" size={20} />
        </button>
        <button
          type="button"
          data-ui="icon-button"
          aria-label={paused() ? t("player.play") : t("player.pause")}
          onClick={() => setPaused((v) => !v)}
        >
          <Icon name={paused() ? "play" : "pause"} size={20} />
        </button>
        <span data-ui="wrapped-count">
          {t("stats.wrapped.count", { n: index() + 1, total: p.cards.length })}
        </span>
        <button
          type="button"
          data-ui="icon-button"
          aria-label={t("stats.wrapped.next")}
          title={t("stats.wrapped.next")}
          disabled={index() >= p.cards.length - 1}
          onClick={() => go(1)}
        >
          <Icon name="next" size={20} />
        </button>
        <Dynamic component={slot("Button")} onClick={() => void save()} disabled={saving()}>
          {t("stats.wrapped.save")}
        </Dynamic>
      </div>
    </dialog>
  );
}
