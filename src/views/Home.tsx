// Home (docs/specs/discovery.md): greeting and quick access, your mixes,
// recent listening, YouTube Music shelves (cached, revalidated), new releases
// from the artists you follow or play most, and your saved albums/artists.
import { A, useNavigate } from "@solidjs/router";
import { createResource, For, onCleanup, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { AlbumCard, ArtistCard, ShelfCards, TrackCard } from "../components/Cards";
import { Icon } from "../components/Icon";
import { playTracks } from "../hooks/trackActions";
import { t } from "../i18n";
import { ipc, type PlaylistInfo, type Track } from "../ipc";
import { coverUrl, imgUrl } from "../lib/images";
import { playlistBlurb, playlistTitle } from "../lib/playlistName";
import { library, onLibraryChanged } from "../stores/library";
import { showToast } from "../stores/ui";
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

async function playLocal(p: PlaylistInfo) {
  try {
    const items = await ipc.libPlaylistItems(p.id, 0, 500);
    const tracks = items.map((i) => i.track);
    if (tracks.length > 0) {
      await playTracks({ kind: "playlist", id: p.id, name: playlistTitle(p) }, tracks, 0);
    }
  } catch {
    showToast(t("errors.playFailed"), "error");
  }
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

function MixCard(p: { mix: PlaylistInfo }) {
  const navigate = useNavigate();
  return (
    <Dynamic
      component={slot("PlaylistCard")}
      id={p.mix.id}
      title={playlistTitle(p.mix)}
      subtitle={playlistBlurb(p.mix) || t("page.songs", { count: p.mix.track_count })}
      thumbUrl={p.mix.thumb_url}
      onOpen={() => navigate(`/playlist/${p.mix.id}`)}
      onPlay={() => void playLocal(p.mix)}
    />
  );
}

export default function HomeView() {
  const navigate = useNavigate();
  const [recent, { refetch }] = createResource(() => recentTracks().catch(() => []));
  const [mixes, mixesCtl] = createResource(() => ipc.discoveryMixes().catch(() => []));
  const [releases, releasesCtl] = createResource(() => ipc.discoveryNewReleases().catch(() => []));
  const [home] = createResource(() => ipc.ytmHome().catch(() => null));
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
      <p data-ui="page-title" aria-hidden="true">
        {greeting()}
      </p>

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
          <For each={mixes()}>{(m) => <MixCard mix={m} />}</For>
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

      <For each={home()?.shelves ?? []}>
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
