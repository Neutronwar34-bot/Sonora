// "Share": the song's links on YouTube Music, Spotify and a universal
// song.link page that opens on any platform.
import { createResource, createSignal, For, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { ipc, type ShareLinks, type Track } from "../ipc";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";

const [shareTrack, setShareTrack] = createSignal<Track | null>(null);

/** Opens the share dialog for a track. */
export function openShare(track: Track) {
  setShareTrack(track);
}

function rows(l: ShareLinks | undefined): { label: string; url: string }[] {
  if (!l) return [];
  const out: { label: string; url: string }[] = [];
  if (l.youtube_music) out.push({ label: "YouTube Music", url: l.youtube_music });
  if (l.spotify) out.push({ label: "Spotify", url: l.spotify });
  if (l.apple_music) out.push({ label: "Apple Music", url: l.apple_music });
  if (l.universal) out.push({ label: t("share.universal"), url: l.universal });
  return out;
}

async function copy(url: string) {
  try {
    await navigator.clipboard.writeText(url);
    showToast(t("menu.linkCopied"), "success");
  } catch {
    showToast(t("share.copyFailed"), "error");
  }
}

export function ShareDialogHost() {
  const [links] = createResource(shareTrack, (track) =>
    ipc.shareLinks(track).catch(() => undefined),
  );
  return (
    <Dynamic
      component={slot("Dialog")}
      open={shareTrack() !== null}
      title={t("share.title", { title: shareTrack()?.title ?? "" })}
      onClose={() => setShareTrack(null)}
    >
      <Show
        when={!links.loading}
        fallback={<Dynamic component={slot("Loading")} label={t("share.loading")} />}
      >
        <ul data-ui="share-links">
          <For each={rows(links())}>
            {(row) => (
              <li>
                <span data-ui="share-platform">{row.label}</span>
                <span data-ui="share-url">{row.url}</span>
                <Dynamic
                  component={slot("Button")}
                  variant="ghost"
                  onClick={() => void copy(row.url)}
                >
                  {t("share.copy")}
                </Dynamic>
              </li>
            )}
          </For>
        </ul>
        <Show when={links() && !links()?.spotify}>
          <p data-ui="setting-hint">{t("share.noSpotify")}</p>
        </Show>
        <Show when={rows(links()).length > 1}>
          <Dynamic
            component={slot("Button")}
            onClick={() =>
              void copy(
                rows(links())
                  .map((r) => `${r.label}: ${r.url}`)
                  .join("\n"),
              )
            }
          >
            {t("share.copyAll")}
          </Dynamic>
        </Show>
      </Show>
    </Dynamic>
  );
}
