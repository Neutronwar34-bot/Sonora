// Lyrics of the current track (right panel and "Now playing"). The lines are
// the theme's `LyricsView` slot; this adds states, credit and sync offset.
import { Match, Show, Switch } from "solid-js";
import { Dynamic } from "solid-js/web";
import { MAX_OFFSET_MS, useLyrics } from "../hooks/lyrics";
import { t } from "../i18n";
import { slot } from "../themes/registry";

const STEP_MS = 250;

function seconds(ms: number): string {
  const s = (ms / 1000).toFixed(2).replace(/\.?0+$/, "");
  return `${ms > 0 ? "+" : ""}${s} s`;
}

export default function LyricsPanel(p: { heading?: boolean }) {
  const l = useLyrics();
  const credit = () => {
    const d = l.data();
    if (!d) return "";
    if (d.source === "file") return t("lyrics.fromFile");
    if (d.source === "lrclib") return t("lyrics.credit", { source: "LRCLIB" });
    return d.credit ?? t("lyrics.credit", { source: "YouTube Music" });
  };
  return (
    <section data-ui="lyrics-panel" aria-label={t("lyrics.title")}>
      <Show when={p.heading !== false}>
        <h2 data-ui="panel-title">{t("lyrics.title")}</h2>
      </Show>
      <Switch>
        <Match when={!l.track()}>
          <p data-ui="lyrics-message">{t("player.nothing")}</p>
        </Match>
        <Match when={l.lyrics.loading}>
          <Dynamic component={slot("Loading")} label={t("common.loading")} />
        </Match>
        <Match when={l.lyrics.error}>
          <p data-ui="lyrics-message">{t("lyrics.error")}</p>
        </Match>
        <Match when={!l.data()}>
          <p data-ui="lyrics-message">{t("lyrics.none")}</p>
        </Match>
        <Match when={l.data()?.instrumental}>
          <p data-ui="lyrics-message">{t("lyrics.instrumental")}</p>
        </Match>
        <Match when={l.data()}>
          {(d) => (
            <>
              <Dynamic
                component={slot("LyricsView")}
                lines={l.lines()}
                activeIndex={l.active()}
                onSeek={l.seekTo}
              />
              <footer data-ui="lyrics-footer">
                <Show when={d().synced}>
                  <fieldset data-ui="lyrics-offset">
                    <legend class="visually-hidden">{t("lyrics.offset")}</legend>
                    <span data-ui="lyrics-offset-label" aria-hidden="true">
                      {t("lyrics.syncLabel")}
                    </span>
                    <button
                      type="button"
                      data-ui="button"
                      aria-label={t("lyrics.earlier")}
                      title={t("lyrics.earlier")}
                      disabled={l.offset() <= -MAX_OFFSET_MS}
                      onClick={() => l.changeOffset(l.offset() - STEP_MS)}
                    >
                      −
                    </button>
                    <output aria-live="polite">{seconds(l.offset())}</output>
                    <button
                      type="button"
                      data-ui="button"
                      aria-label={t("lyrics.later")}
                      title={t("lyrics.later")}
                      disabled={l.offset() >= MAX_OFFSET_MS}
                      onClick={() => l.changeOffset(l.offset() + STEP_MS)}
                    >
                      +
                    </button>
                    <Show when={l.offset() !== 0}>
                      <button type="button" data-ui="button" onClick={() => l.changeOffset(0)}>
                        {t("lyrics.resetOffset")}
                      </button>
                    </Show>
                  </fieldset>
                </Show>
                <Show when={!d().synced}>
                  <span data-ui="lyrics-unsynced">{t("lyrics.unsynced")}</span>
                </Show>
                <span data-ui="lyrics-credit">{credit()}</span>
              </footer>
            </>
          )}
        </Match>
      </Switch>
    </section>
  );
}
