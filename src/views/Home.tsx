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
import { ask as askDj } from "../stores/dj";
import { library, onLibraryChanged } from "../stores/library";
import { queue } from "../stores/player";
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
  const [played, playedCtl] = createResource(() =>
    ipc.libRecentPlaylists(12).catch(() => [] as string[]),
  );
  const ytmPersonal = () => !!settings.value?.accounts.ytm_user;
  onCleanup(
    onLibraryChanged((e) => {
      if (e.scope === "mixes") {
        void mixesCtl.refetch();
        void releasesCtl.refetch();
      } else {
        void refetch();
        void playedCtl.refetch();
      }
    }),
  );
  const empty = () =>
    (recent()?.length ?? 0) === 0 &&
    library.playlists.length === 0 &&
    library.albums.length === 0 &&
    library.artists.length === 0;
  /** Quick access (8 tiles): liked, then the playlists listened to most
   * recently (the one playing first), topped up with mixes and pinned ones.
   * Never by last change: the sync keeps changing playlists nobody played. */
  const quick = () => {
    const all = [...library.playlists, ...(mixes() ?? [])];
    const byId = new Map(all.map((p) => [p.id, p]));
    const ctx = queue.value?.context;
    const ids = [ctx?.kind === "playlist" ? ctx.id : null, ...(played() ?? [])];
    const out: typeof all = [];
    const add = (p: (typeof all)[number] | undefined) => {
      if (p && !out.includes(p) && out.length < 7) out.push(p);
    };
    for (const id of ids) if (id) add(byId.get(id));
    for (const m of mixes() ?? []) add(m);
    for (const p of library.playlists) if (p.pinned) add(p);
    return out;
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

      {/* The DJ opens the mixes, like on Spotify's home. */}
      <Dynamic component={slot("ShelfRow")} title={t("home.mixes")} layout="row">
        <div data-ui="card" data-dj>
          <button type="button" data-ui="card-open" onClick={() => navigate("/dj")}>
            <span data-ui="dj-cover" aria-hidden="true">
              <Icon name="dj" size={56} />
            </span>
            <span data-ui="card-title">{t("nav.dj")}</span>
            <span data-ui="card-subtitle">{t("dj.cardSubtitle")}</span>
          </button>
          <button
            type="button"
            data-ui="card-play"
            class="round"
            aria-label={t("dj.start")}
            onClick={() => {
              void askDj("");
              navigate("/dj");
            }}
          >
            <Icon name="play" />
          </button>
        </div>
        <For each={mixes()}>{(m) => <LocalPlaylistCard playlist={m} />}</For>
      </Dynamic>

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
