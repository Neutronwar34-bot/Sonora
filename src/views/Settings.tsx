import { For } from "solid-js";
import { type LanguagePref, t } from "../i18n";
import type { AppearanceSettings } from "../ipc";
import { settings, updateSettings } from "../stores/settings";

const LANGUAGES: { value: LanguagePref; key: Parameters<typeof t>[0] }[] = [
  { value: "system", key: "settings.language.system" },
  { value: "es", key: "settings.language.es" },
  { value: "en", key: "settings.language.en" },
];

export default function SettingsView() {
  const appearance = () => settings.value?.appearance;

  const setLanguage = (language: AppearanceSettings["language"]) => {
    const current = appearance();
    if (current) void updateSettings({ appearance: { ...current, language } });
  };

  return (
    <section data-ui="view" data-view="settings">
      <h1 data-ui="page-title">{t("nav.settings")}</h1>
      <label data-ui="field">
        <span>{t("settings.language")}</span>
        <select
          value={appearance()?.language ?? "system"}
          disabled={!appearance()}
          onChange={(e) => setLanguage(e.currentTarget.value as AppearanceSettings["language"])}
        >
          <For each={LANGUAGES}>{(l) => <option value={l.value}>{t(l.key)}</option>}</For>
        </select>
      </label>
    </section>
  );
}
