// Sonora's DJ (T5.8): ask in plain words — or by voice with Windows
// dictation (Win+H) or the phone keyboard's microphone — and the DJ plays a
// set and talks between blocks. "Share" makes an image for social media.
import { createSignal, For, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { Icon } from "../components/Icon";
import TrackList from "../components/TrackList";
import { t } from "../i18n";
import { ipc } from "../ipc";
import { artistNames } from "../lib/format";
import { isAndroid } from "../lib/platform";
import { renderCard } from "../lib/wrappedImage";
import { ask, busy, canSpeak, messages, set, setVoice, switchUp, voice } from "../stores/dj";
import { createPlaylist } from "../stores/library";
import { player } from "../stores/player";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";

const SUGGESTIONS = [
  "dj.try.chill",
  "dj.try.party",
  "dj.try.decade",
  "dj.try.new",
  "dj.try.favorites",
  "dj.try.month",
] as const;

export default function DjView() {
  const [text, setText] = createSignal("");
  const [sharing, setSharing] = createSignal(false);
  let log: HTMLDivElement | undefined;

  const send = async (value: string) => {
    setText("");
    await ask(value);
    queueMicrotask(() => log?.scrollTo({ top: log.scrollHeight, behavior: "smooth" }));
  };

  const share = async () => {
    const tr = player.value?.current?.track;
    const s = set();
    if (!tr || sharing()) return;
    setSharing(true);
    try {
      const index = s?.tracks.findIndex((x) => x.video_id === tr.video_id) ?? -1;
      const next = s && index >= 0 ? s.tracks.slice(index + 1, index + 6) : [];
      const data = await renderCard({
        eyebrow: t("dj.shareEyebrow"),
        title: tr.title,
        value: artistNames(tr),
        lines: [...(s ? [s.title] : []), ...next.map((x) => `${x.title} · ${artistNames(x)}`)],
      });
      const path = await ipc.savePng(`Sonora DJ - ${tr.title}`, data);
      if (path) showToast(t("dj.shared"), "success");
    } catch {
      showToast(t("errors.saveFailed"), "error");
    } finally {
      setSharing(false);
    }
  };

  return (
    <section data-ui="view" data-view="dj">
      <Dynamic component={slot("PageTitle")} text={t("nav.dj")} />
      <p data-ui="setting-hint">{t("dj.intro")}</p>

      <div data-ui="dj-actions">
        <Dynamic
          component={slot("Button")}
          variant="primary"
          disabled={busy()}
          onClick={() => void send("")}
        >
          {set() ? t("dj.again") : t("dj.start")}
        </Dynamic>
        <Show when={set()}>
          {(s) => (
            <>
              <Dynamic component={slot("Button")} disabled={busy()} onClick={() => switchUp()}>
                {t("dj.switchUp")}
              </Dynamic>
              <Dynamic
                component={slot("Button")}
                onClick={() =>
                  void createPlaylist(`DJ · ${s().title}`, s().tracks).then((p) =>
                    showToast(
                      t("playlist.added", { count: s().tracks.length, name: p.name }),
                      "success",
                    ),
                  )
                }
              >
                {t("dj.savePlaylist")}
              </Dynamic>
            </>
          )}
        </Show>
        <Dynamic
          component={slot("Button")}
          disabled={sharing() || !player.value?.current}
          onClick={() => void share()}
        >
          {t("dj.share")}
        </Dynamic>
        <Show when={canSpeak()}>
          <label data-ui="check">
            <input
              type="checkbox"
              checked={voice()}
              onChange={(e) => setVoice(e.currentTarget.checked)}
            />
            <span title={isAndroid ? undefined : t("dj.voiceNatural")}>{t("dj.voice")}</span>
          </label>
        </Show>
      </div>

      <Show when={set()}>
        {(s) => (
          <p data-ui="dj-now">
            <Icon name="dj" size={16} /> {s().title}
          </p>
        )}
      </Show>

      <div data-ui="dj-log" ref={log} aria-live="polite">
        <For each={messages()} fallback={<p data-ui="setting-hint">{t("dj.empty")}</p>}>
          {(m) => (
            <p data-ui="dj-message" data-from={m.from}>
              {m.text}
            </p>
          )}
        </For>
        <Show when={busy()}>
          <Dynamic component={slot("Loading")} label={t("dj.thinking")} />
        </Show>
      </div>

      <div data-ui="dj-suggestions">
        <For each={SUGGESTIONS}>
          {(key) => (
            <button
              type="button"
              data-ui="chip"
              disabled={busy()}
              onClick={() => void send(t(key))}
            >
              {t(key)}
            </button>
          )}
        </For>
      </div>

      <form
        data-ui="dj-input"
        onSubmit={(e) => {
          e.preventDefault();
          if (text().trim()) void send(text());
        }}
      >
        <input
          data-ui="input"
          type="text"
          enterkeyhint="send"
          aria-label={t("dj.askLabel")}
          placeholder={t("dj.askPlaceholder")}
          value={text()}
          onInput={(e) => setText(e.currentTarget.value)}
        />
        <Dynamic
          component={slot("Button")}
          variant="primary"
          disabled={busy() || !text().trim()}
          onClick={() => void send(text())}
        >
          {t("dj.ask")}
        </Dynamic>
      </form>
      <p data-ui="setting-hint">{t("dj.voiceHint")}</p>

      <Show when={set()}>
        {(s) => (
          <section data-ui="dj-set" aria-label={t("dj.inThisSet")}>
            <h2 data-ui="section-title">{t("dj.inThisSet")}</h2>
            <TrackList
              tracks={s().tracks}
              context={{ kind: "radio", seed: `DJ · ${s().title}` }}
              label={t("dj.inThisSet")}
              header={false}
            />
          </section>
        )}
      </Show>
    </section>
  );
}
