// "For you" (T5.9): shelves built from what the listener plays — songs like
// their top artists', similar artists, the base platform's own mixes and
// Sonora's genre/decade/artist mixes — instead of the country's charts.
import { createResource, For, Match, Show, Switch } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { type ForYouShelf, ipc } from "../ipc";
import { genreName } from "../lib/playlistName";
import { slot } from "../themes/registry";
import { ArtistCard, LocalPlaylistCard, ShelfCards, TrackCard } from "./Cards";

function title(s: ForYouShelf): string {
  switch (s.kind) {
    case "because":
      return t("forYou.because", { name: s.subject });
    case "similar":
      return t("forYou.similar", { name: s.subject });
    case "spotify":
      return t("forYou.spotify");
    case "genre":
      return t("forYou.genre", { genre: genreName(s.subject) });
    default:
      return t("forYou.mixes");
  }
}

export default function ForYouShelves(p: { skip?: string[]; empty?: boolean }) {
  const [shelves] = createResource(() => ipc.tasteForYou(false).catch(() => [] as ForYouShelf[]));
  const visible = () => (shelves() ?? []).filter((s) => !(p.skip ?? []).includes(s.kind));
  return (
    <Switch>
      <Match when={shelves.loading && !shelves()}>
        <Show when={p.empty}>
          <Dynamic component={slot("Loading")} label={t("common.loading")} shape="cards" />
        </Show>
      </Match>
      <Match when={visible().length === 0}>
        <Show when={p.empty}>
          <Dynamic
            component={slot("EmptyState")}
            title={t("forYou.emptyTitle")}
            message={t("forYou.emptyMessage")}
          />
        </Show>
      </Match>
      <Match when={true}>
        <For each={visible()}>
          {(shelf) => (
            <Dynamic component={slot("ShelfRow")} title={title(shelf)} layout="row">
              <For each={shelf.playlists}>{(pl) => <LocalPlaylistCard playlist={pl} />}</For>
              <ShelfCards items={shelf.catalog} />
              <For each={shelf.artists}>{(a) => <ArtistCard artist={a} />}</For>
              <For each={shelf.tracks}>
                {(_, i) => (
                  <TrackCard tracks={shelf.tracks} index={i()} context={{ kind: "tracks" }} />
                )}
              </For>
            </Dynamic>
          )}
        </For>
      </Match>
    </Switch>
  );
}
