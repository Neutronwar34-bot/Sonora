// "Ver créditos" (like Spotify's "Show credits"): who made the song, its
// album and year, length, whether it's explicit, and where it comes from.
import { A } from "@solidjs/router";
import { createSignal, For, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import type { Track } from "../ipc";
import { formatDuration } from "../lib/format";
import { slot } from "../themes/registry";
import { artistHref } from "./ArtistLinks";

const [credits, setCredits] = createSignal<Track | null>(null);

export function openCredits(track: Track) {
  setCredits(track);
}

export default function CreditsDialogHost() {
  let ref: HTMLDialogElement | undefined;
  const close = () => {
    ref?.close();
    setCredits(null);
  };
  return (
    <Show when={credits()}>
      {(tr) => (
        <dialog
          ref={(el) => {
            ref = el;
            queueMicrotask(() => el.showModal());
          }}
          data-ui="credits"
          aria-label={t("credits.title")}
          onCancel={(e) => {
            e.preventDefault();
            close();
          }}
        >
          <h2 data-ui="shelf-title">{t("credits.title")}</h2>
          <dl data-ui="credits-list">
            <dt>{t("credits.song")}</dt>
            <dd>{tr().title}</dd>
            <dt>{t("credits.artists")}</dt>
            <dd>
              <For each={tr().artists}>
                {(a, i) => (
                  <>
                    {i() > 0 && ", "}
                    <A href={artistHref(a)} data-ui="plain-link" onClick={close}>
                      {a.name}
                    </A>
                  </>
                )}
              </For>
            </dd>
            <Show when={tr().album}>
              {(al) => (
                <>
                  <dt>{t("credits.album")}</dt>
                  <dd>
                    <Show when={al().id} fallback={al().title}>
                      {(id) => (
                        <A href={`/album/${id()}`} data-ui="plain-link" onClick={close}>
                          {al().title}
                        </A>
                      )}
                    </Show>
                  </dd>
                </>
              )}
            </Show>
            <Show when={tr().year}>
              <dt>{t("credits.year")}</dt>
              <dd>{tr().year}</dd>
            </Show>
            <Show when={tr().duration_ms}>
              {(ms) => (
                <>
                  <dt>{t("credits.duration")}</dt>
                  <dd>{formatDuration(ms())}</dd>
                </>
              )}
            </Show>
            <dt>{t("credits.explicit")}</dt>
            <dd>{tr().explicit ? t("credits.yes") : t("credits.no")}</dd>
            <dt>{t("credits.source")}</dt>
            <dd>
              {tr().kind === "local"
                ? t("credits.local")
                : tr().kind === "video"
                  ? t("credits.video")
                  : t("credits.ytm")}
            </dd>
          </dl>
          <Dynamic component={slot("Button")} onClick={close}>
            {t("common.close")}
          </Dynamic>
        </dialog>
      )}
    </Show>
  );
}
