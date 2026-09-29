// Which library the views show (docs/specs/base-platform.md, "Library
// sources"): everything, only YouTube Music or only Spotify.
import { For } from "solid-js";
import { type MessageKey, t } from "../i18n";
import type { LibrarySource } from "../ipc";
import { settings, updateSettings } from "../stores/settings";
import { showToast } from "../stores/ui";

const OPTIONS: { value: LibrarySource; label: MessageKey }[] = [
  { value: "all", label: "source.all" },
  { value: "ytm", label: "source.ytm" },
  { value: "spotify", label: "source.spotify" },
];

export function librarySource(): LibrarySource {
  return settings.value?.library.source ?? "all";
}

/** Label of a platform (`sonora`, `ytm`, `spotify`). */
export function originLabel(origin: string): string {
  return origin === "ytm" || origin === "spotify" || origin === "sonora"
    ? t(`origin.${origin}`)
    : origin;
}

export default function LibrarySourceSwitch() {
  const choose = (source: LibrarySource) => {
    const library = settings.value?.library;
    if (!library || library.source === source) return;
    updateSettings({ library: { ...library, source } }).catch(() =>
      showToast(t("errors.saveFailed"), "error"),
    );
  };
  return (
    <fieldset data-ui="source-switch" aria-label={t("source.label")}>
      <For each={OPTIONS}>
        {(o) => (
          <button
            type="button"
            data-ui="source-option"
            aria-pressed={librarySource() === o.value}
            onClick={() => choose(o.value)}
          >
            {t(o.label)}
          </button>
        )}
      </For>
    </fieldset>
  );
}
