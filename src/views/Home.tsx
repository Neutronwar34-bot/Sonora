// Minimal home (phase 1): quick access to the library and recent listening.
// The full home with YouTube Music shelves arrives in phase 2.
import { A, useNavigate } from "@solidjs/router";
import { createResource, For, onCleanup, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { AlbumCard, ArtistCard, TrackCard } from "../components/Cards";
import { Icon } from "../components/Icon";
import { t } from "../i18n";
import { ipc, type Track } from "../ipc";
import { coverUrl, imgUrl } from "../lib/images";
import { library, onLibraryChanged } from "../stores/library";
import { slot } from "../themes/registry";

function greeting(): string {
  const h = new Date().getHours();
  return t(
    h < 6 ? "home.night" : h < 12 ? "home.morning" : h < 20 ? "home.afternoon" : "home.night",
  );
}

/** Distinct recently played tracks, newest first. */
async function recentTracks(): Promise<Track[]> {
  const plays = await ipc.libRecentPlays(0, 100);
  const seen = new Set<string>();
  const out: Track[] = [];
  for (const p of plays) {
    if (seen.has(p.track.video_id)) continue;
    seen.add(p.track.video_id);
    out.push(p.track);
    if (out.length === 12) break;
  }
  return out;
}

function QuickTile(p: { href: string; title: string; thumb: string | null; icon?: "heart" }) {
  return (
    <A href={p.href} data-ui="quick-tile">
      <Show
        when={p.thumb}
        fallback={
          <span data-ui="quick-icon" aria-hidden="true">
            <Icon name={p.icon ?? "library"} />
          </span>
        }
      >
        {(src) => <img src={imgUrl(src(), 64)} alt="" loading="lazy" decoding="async" />}
      </Show>
      <span data-ui="quick-title">{p.title}</span>
    </A>
  );
}

export default function HomeView() {
  const navigate = useNavigate();
  const [recent, { refetch }] = createResource(() => recentTracks().catch(() => []));
  onCleanup(onLibraryChanged(() => void refetch()));
  const empty = () =>
    (recent()?.length ?? 0) === 0 &&
    library.playlists.length === 0 &&
    library.albums.length === 0 &&
    library.artists.length === 0;

  return (
    <section data-ui="view" data-view="home">
      <h1 class="visually-hidden">{t("nav.home")}</h1>
      <p data-ui="page-title" aria-hidden="true">
        {greeting()}
      </p>

      <div data-ui="quick-grid">
        <QuickTile href="/liked" title={t("nav.liked")} thumb={null} icon="heart" />
        <For each={library.playlists.slice(0, 7)}>
          {(p) => (
            <QuickTile
              href={`/playlist/${p.id}`}
              title={p.name}
              thumb={coverUrl(p.cover_path) ?? p.thumb_url}
            />
          )}
        </For>
      </div>

      <Show when={empty() && !recent.loading}>
        <Dynamic
          component={slot("EmptyState")}
          title={t("home.emptyTitle")}
          message={t("home.emptyMessage")}
        >
          <Dynamic component={slot("Button")} variant="primary" onClick={() => navigate("/search")}>
            {t("nav.search")}
          </Dynamic>
        </Dynamic>
      </Show>

      <Show when={(recent()?.length ?? 0) > 0}>
        <Dynamic
          component={slot("ShelfRow")}
          title={t("home.recent")}
          layout="row"
          action={<A href="/history">{t("page.showAll")}</A>}
        >
          <For each={recent()}>
            {(_, i) => (
              <TrackCard tracks={recent() ?? []} index={i()} context={{ kind: "tracks" }} />
            )}
          </For>
        </Dynamic>
      </Show>
      <Show when={library.albums.length > 0}>
        <Dynamic
          component={slot("ShelfRow")}
          title={t("home.albums")}
          layout="row"
          action={<A href="/library?tab=albums">{t("page.showAll")}</A>}
        >
          <For each={library.albums.slice(0, 12)}>{(a) => <AlbumCard album={a} />}</For>
        </Dynamic>
      </Show>
      <Show when={library.artists.length > 0}>
        <Dynamic
          component={slot("ShelfRow")}
          title={t("home.artists")}
          layout="row"
          action={<A href="/library?tab=artists">{t("page.showAll")}</A>}
        >
          <For each={library.artists.slice(0, 12)}>{(a) => <ArtistCard artist={a} />}</For>
        </Dynamic>
      </Show>
    </section>
  );
}
