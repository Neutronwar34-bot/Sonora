// Home (docs/specs/discovery.md): greeting and quick access, your mixes,
// recent listening, YouTube Music shelves (cached, revalidated), new releases
// from the artists you follow or play most, and your saved albums/artists.
import { A, useNavigate } from "@solidjs/router";
import { createResource, For, onCleanup, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import {
  AlbumCard,
  ArtistCard,
  LocalPlaylistCard,
  ShelfCards,
  TrackCard,
} from "../components/Cards";
import ForYouShelves from "../components/ForYouShelves";
import { Icon } from "../components/Icon";
import { t } from "../i18n";
import { ipc, type Track } from "../ipc";
import { coverUrl } from "../lib/images";
import { playlistTitle } from "../lib/playlistName";
import { library, onLibraryChanged } from "../stores/library";
import { settings } from "../stores/settings";
import { slot } from "../themes/registry";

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
        {(src) => <Dynamic component={slot("CoverArt")} url={src()} size={56} alt="" />}
      </Show>
      <span data-ui="quick-title">{p.title}</span>
    </A>
  );
}

export default function HomeView() {
  const navigate = useNavigate();
  const [recent, { refetch }] = createResource(() => recentTracks().catch(() => []));
  const [mixes, mixesCtl] = createResource(() => ipc.discoveryMixes().catch(() => []));
  const [releases, releasesCtl] = createResource(() => ipc.discoveryNewReleases().catch(() => []));
  const [home] = createResource(() => ipc.ytmHome().catch(() => null));
  const ytmPersonal = () => !!settings.value?.accounts.ytm_user;
  onCleanup(
    onLibraryChanged((e) => {
      if (e.scope === "mixes") {
        void mixesCtl.refetch();
        void releasesCtl.refetch();
      } else {
        void refetch();
      }
    }),
  );
  const empty = () =>
    (recent()?.length ?? 0) === 0 &&
    library.playlists.length === 0 &&
    library.albums.length === 0 &&
    library.artists.length === 0;
  /** Quick access: liked, a couple of mixes and the latest playlists (8 tiles). */
  const quick = () => {
    const recentPlaylists = [...library.playlists].sort((a, b) => b.updated_at - a.updated_at);
    return [...(mixes() ?? []).slice(0, 2), ...recentPlaylists].slice(0, 7);
  };

  return (
    <section data-ui="view" data-view="home">
      <h1 class="visually-hidden">{t("nav.home")}</h1>
      {/* The app's name instead of "Good morning" (the user's request). */}
      <Dynamic component={slot("PageTitle")} text="Sonora" decorative />

      <div data-ui="quick-grid">
        <QuickTile href="/liked" title={t("nav.liked")} thumb={null} icon="heart" />
        <For each={quick()}>
          {(p) => (
            <QuickTile
              href={`/playlist/${p.id}`}
              title={playlistTitle(p)}
              thumb={coverUrl(p.cover_path) ?? p.thumb_url}
            />
          )}
        </For>
      </div>

      <Show when={empty() && !recent.loading && (mixes()?.length ?? 0) === 0}>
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

      <Show when={(mixes()?.length ?? 0) > 0}>
        <Dynamic component={slot("ShelfRow")} title={t("home.mixes")} layout="row">
          <For each={mixes()}>{(m) => <LocalPlaylistCard playlist={m} />}</For>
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

      {/* What the listener plays first; the catalog's generic shelves after. */}
      <ForYouShelves skip={["mixes"]} />

      {/* Without a YouTube Music session these are the country's generic
          shelves (not the listener's taste): they stay in Explore → Charts. */}
      <For each={ytmPersonal() ? (home()?.shelves ?? []) : []}>
        {(shelf) => (
          <Dynamic component={slot("ShelfRow")} title={shelf.title} layout="row">
            <ShelfCards items={shelf.items} />
          </Dynamic>
        )}
      </For>

      <Show when={(releases()?.length ?? 0) > 0}>
        <Dynamic component={slot("ShelfRow")} title={t("home.newReleases")} layout="row">
          <For each={releases()}>{(a) => <AlbumCard album={a} />}</For>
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
