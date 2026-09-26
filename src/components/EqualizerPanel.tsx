// Right panel with the equalizer: on/off, presets, preamp and 10 bands.
// The sliders themselves are the theme's `EqualizerPanel` slot.
import { For, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import type { EqualizerSettings } from "../ipc";
import { EQ_PRESETS } from "../lib/eqPresets";
import { settings, updateSettings } from "../stores/settings";
import { slot } from "../themes/registry";

function save(changes: Partial<EqualizerSettings>) {
  const current = settings.value?.equalizer;
  if (current) void updateSettings({ equalizer: { ...current, ...changes } });
}

export default function EqualizerPanel() {
  const eq = () => settings.value?.equalizer;
  const bands = () => {
    const b = eq()?.bands ?? [];
    return Array.from({ length: 10 }, (_, i) => b[i] ?? 0);
  };
  return (
    <section data-ui="eq-panel" aria-labelledby="eq-title">
      <h2 id="eq-title" data-ui="panel-title">
        {t("eq.title")}
      </h2>
      <Show when={eq()}>
        {(e) => (
          <>
            <label data-ui="check">
              <input
                type="checkbox"
                checked={e().enabled}
                onChange={(ev) => save({ enabled: ev.currentTarget.checked })}
              />
              {t("eq.enabled")}
            </label>
            <label data-ui="field">
              <span data-ui="field-label">{t("eq.preset")}</span>
              <select
                data-ui="select"
                value={e().preset}
                onChange={(ev) => {
                  const p = EQ_PRESETS.find((x) => x.id === ev.currentTarget.value);
                  if (p) save({ preset: p.id, bands: [...p.bands], enabled: true });
                }}
              >
                <For each={EQ_PRESETS}>{(p) => <option value={p.id}>{t(p.label)}</option>}</For>
                <Show when={e().preset === "custom"}>
                  <option value="custom">{t("eq.preset.custom")}</option>
                </Show>
              </select>
            </label>
            <fieldset data-ui="eq-body" disabled={!e().enabled}>
              <legend class="visually-hidden">{t("eq.title")}</legend>
              <Dynamic
                component={slot("EqualizerPanel")}
                bands={bands()}
                preamp={e().preamp}
                onBand={(i: number, gainDb: number) => {
                  const next = bands();
                  next[i] = gainDb;
                  save({ bands: next, preset: "custom" });
                }}
                onPreamp={(gainDb: number) => save({ preamp: gainDb })}
              />
            </fieldset>
          </>
        )}
      </Show>
    </section>
  );
}
