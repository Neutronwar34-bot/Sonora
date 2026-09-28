// The Wrapped: the stats of a period as full-screen cards (the theme's
// `WrappedCard`), one at a time, each one exportable as a PNG drawn with the
// theme's colors and fonts.
import { createEffect, createSignal, For, onCleanup, Show } from "solid-js";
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

export default function Wrapped(p: WrappedProps) {
  let ref: HTMLDialogElement | undefined;
  const [index, setIndex] = createSignal(0);
  const [saving, setSaving] = createSignal(false);
  const card = () => p.cards[index()];
  const go = (delta: number) =>
    setIndex((i) => Math.min(p.cards.length - 1, Math.max(0, i + delta)));

  createEffect(() => {
    if (!ref) return;
    if (p.open && !ref.open) {
      setIndex(0);
      ref.showModal();
    }
    if (!p.open && ref.open) ref.close();
  });
  onCleanup(() => ref?.close());

  const save = async () => {
    const c = card();
    if (!c || saving()) return;
    setSaving(true);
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

  return (
    <dialog
      ref={ref}
      data-ui="wrapped"
      aria-label={t("stats.wrapped.title")}
      onCancel={(e) => {
        e.preventDefault();
        p.onClose();
      }}
      onKeyDown={(e) => {
        if (e.key === "ArrowRight") go(1);
        else if (e.key === "ArrowLeft") go(-1);
      }}
    >
      <Show when={card()}>
        {(c) => (
          <div data-ui="wrapped-stage" aria-live="polite">
            <Dynamic component={slot("WrappedCard")} title={c().title} value={c().value}>
              <p data-ui="wrapped-eyebrow">{c().eyebrow}</p>
              <Show when={c().lines.length > 0}>
                <ol data-ui="wrapped-lines">
                  <For each={c().lines}>{(line) => <li>{line}</li>}</For>
                </ol>
              </Show>
            </Dynamic>
          </div>
        )}
      </Show>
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
        <Dynamic component={slot("Button")} variant="ghost" onClick={() => p.onClose()}>
          {t("common.close")}
        </Dynamic>
      </div>
    </dialog>
  );
}
