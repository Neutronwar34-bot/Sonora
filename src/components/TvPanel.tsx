// YouTube on the TV: the "Link a TV" dialog (the code the TV's YouTube app
// shows) and, while the TV plays, a strip with its controls.
import { createSignal, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { activeTv, controlTv, pairing, pairTv, setPairing, tvPlaying } from "../stores/tv";
import { slot } from "../themes/registry";
import { Icon } from "./Icon";

function PairDialog() {
  const [code, setCode] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const submit = async () => {
    setBusy(true);
    const ok = await pairTv(code());
    setBusy(false);
    if (ok) {
      setCode("");
      setPairing(false);
    }
  };
  return (
    <Dynamic
      component={slot("Dialog")}
      title={t("tv.pairTitle")}
      open={pairing()}
      onClose={() => setPairing(false)}
    >
      <ol data-ui="tv-steps">
        <li>{t("tv.step1")}</li>
        <li>{t("tv.step2")}</li>
        <li>{t("tv.step3")}</li>
      </ol>
      <form
        data-ui="toolbar"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <input
          data-ui="input"
          type="text"
          inputmode="numeric"
          autocomplete="off"
          placeholder="123 456 789 012"
          aria-label={t("tv.code")}
          value={code()}
          onInput={(e) => setCode(e.currentTarget.value)}
        />
        <Dynamic
          component={slot("Button")}
          variant="primary"
          disabled={busy() || code().replace(/\D/g, "").length < 8}
          onClick={() => void submit()}
        >
          {t("tv.pair")}
        </Dynamic>
      </form>
    </Dynamic>
  );
}

export default function TvPanel() {
  return (
    <>
      <PairDialog />
      <Show when={activeTv()}>
        {(tv) => (
          <section data-ui="tv-bar" aria-label={t("tv.on", { name: tv().name })}>
            <span data-ui="tv-name">📺 {t("tv.on", { name: tv().name })}</span>
            <button
              type="button"
              data-ui="icon-button"
              aria-label={t("player.previous")}
              onClick={() => void controlTv("previous")}
            >
              <Icon name="previous" />
            </button>
            <button
              type="button"
              data-ui="icon-button"
              aria-label={tvPlaying() ? t("player.pause") : t("player.play")}
              onClick={() => void controlTv(tvPlaying() ? "pause" : "play")}
            >
              <Icon name={tvPlaying() ? "pause" : "play"} />
            </button>
            <button
              type="button"
              data-ui="icon-button"
              aria-label={t("player.next")}
              onClick={() => void controlTv("next")}
            >
              <Icon name="next" />
            </button>
            <Dynamic
              component={slot("Button")}
              variant="ghost"
              onClick={() => void controlTv("stop")}
            >
              {t("tv.stop")}
            </Dynamic>
          </section>
        )}
      </Show>
    </>
  );
}
