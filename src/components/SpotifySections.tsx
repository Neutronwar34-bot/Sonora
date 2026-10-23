// The listener's Spotify home, divided in sections as Spotify divides it
// ("Hecho para ti", "Tus mixes más escuchados"...). A playlist the mirror
// already brought opens in Sonora; another one is imported (it shows up in
// the library); albums and artists open a search.
import { useNavigate } from "@solidjs/router";
import { createResource, For, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { type MessageKey, t } from "../i18n";
import { ipc, type SpotifyHomeItem } from "../ipc";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";

export default function SpotifySections() {
  const navigate = useNavigate();
  const [sections] = createResource(() =>
    ipc
      .spotifyHome(Intl.DateTimeFormat().resolvedOptions().timeZone ?? "", false)
      .catch(() => null),
  );
  const open = async (item: SpotifyHomeItem) => {
    if (item.local_id) {
      navigate(`/playlist/${item.local_id}`);
      return;
    }
    if (item.kind !== "playlist") {
      navigate(`/search?q=${encodeURIComponent(item.name)}`);
      return;
    }
    try {
      await ipc.syncStart("import", "spotify", item.id, item.name, true);
      showToast(t("spotifyHome.importing", { name: item.name }), "success");
    } catch {
      showToast(t("errors.saveFailed"), "error");
    }
  };
  return (
    <>
      <Show when={sections() === null}>
        <p data-ui="setting-hint">{t("spotifyHome.failed")}</p>
      </Show>
      <For each={sections() ?? []}>
        {(section) => (
          <Dynamic component={slot("ShelfRow")} title={section.title} layout="row">
            <For each={section.items}>
              {(item) => (
                <Dynamic
                  component={slot("PlaylistCard")}
                  id={`spotify:${item.id}`}
                  title={item.name}
                  subtitle={item.subtitle || t(`spotifyHome.kind.${item.kind}` as MessageKey)}
                  thumbUrl={item.image}
                  onOpen={() => void open(item)}
                  onPlay={() => void open(item)}
                />
              )}
            </For>
          </Dynamic>
        )}
      </For>
    </>
  );
}
