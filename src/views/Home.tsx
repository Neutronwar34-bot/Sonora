// Home (docs/specs/discovery.md): greeting and quick access, your mixes,
// recent listening, YouTube Music shelves (cached, revalidated), new releases
// from the artists you follow or play most, and your saved albums/artists.
import { A, useNavigate } from "@solidjs/router";
import { createResource, createSignal, For, onCleanup, Show } from "solid-js";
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
import SpotifySections from "../components/SpotifySections";
import { type MessageKey, t } from "../i18n";
import { ipc, type RecentContext, type Track } from "../ipc";
import { coverUrl } from "../lib/images";
import { isWeb } from "../lib/platform";
import { playlistTitle } from "../lib/playlistName";
import { ask as askDj } from "../stores/dj";
import { library, onLibraryChanged } from "../stores/library";
import { player, queue } from "../stores/player";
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

type HomeSource = "all" | "sonora" | "ytm" | "spotify";
const HOME_SOURCE_KEY = "sonora.home.source";

function readSource(): HomeSource {
  try {
    const v = localStorage.getItem(HOME_SOURCE_KEY);
    if (v === "all" || v === "ytm" || v === "spotify") return v;
  } catch {
    // No storage: Sonora's home.
  }
  return "sonora";
}

export default function HomeView() {
  const navigate = useNavigate();
  const [recent, { refetch }] = createResource(() => recentTracks().catch(() => []));
  const [mixes, mixesCtl] = createResource(() => ipc.discoveryMixes().catch(() => []));
  const [releases, releasesCtl] = createResource(() => ipc.discoveryNewReleases().catch(() => []));
  const [home] = createResource(() => ipc.ytmHome().catch(() => null));
  const [played, playedCtl] = createResource(() =>
    ipc.libRecentContexts(12).catch(() => [] as RecentContext[]),
  );
  const ytmPersonal = () => !!settings.value?.accounts.ytm_user;
  // Which platform's home shows: Sonora's, YouTube Music's, Spotify's or
  // all of them; a platform is offered only when its account is connected.
  const sources = (): HomeSource[] => {
    const list: HomeSource[] = ["sonora"];
    if (ytmPersonal()) list.push("ytm");
    if (settings.value?.accounts.spotify_web) list.push("spotify");
    return list.length > 1 ? ["all", ...list] : list;
  };
  const [picked, setPicked] = createSignal<HomeSource>(readSource());
  const source = () => (sources().includes(picked()) ? picked() : "sonora");
  const shows = (s: HomeSource) => source() === "all" || source() === s;
  const chooseSource = (s: HomeSource) => {
    setPicked(s);
    try {
      localStorage.setItem(HOME_SOURCE_KEY, s);
    } catch {
      // The choice lasts this session.
    }
  };
  /** Discover Weekly (and its genre editions) and the Release Radar. */
  const isDiscovery = (system: string | null) =>
    system === "discover_weekly" || system === "release_radar" || !!system?.startsWith("discover_");
  const discovery = () =>
    (mixes() ?? [])
      .filter((m) => isDiscovery(m.system))
      .sort(
        (a, b) => Number(b.system === "discover_weekly") - Number(a.system === "discover_weekly"),
      );
  const otherMixes = () => (mixes() ?? []).filter((m) => !isDiscovery(m.system));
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
  /** Quick access (up to 8 tiles): liked, then only what the listener
   * played from most recently (playlists, albums, artists, DJ sessions),
   * the one playing first. Nothing a sync loaded, no fillers. */
  const quick = () => {
    const local = new Map(
      [...library.playlists, ...(mixes() ?? [])].map((p) => [p.id, p] as const),
    );
    const tiles: { key: string; href: string; title: string; thumb: string | null }[] = [];
    const add = (kind: string, id: string, name: string, thumb: string | null) => {
      const key = `${kind}:${id}`;
      if (tiles.length >= 7 || tiles.some((x) => x.key === key)) return;
      const pl = kind === "playlist" ? local.get(id) : undefined;
      const href = kind === "dj" ? "/dj" : `/${kind}/${id}`;
      tiles.push({
        key,
        href,
        title: pl ? playlistTitle(pl) : name,
        thumb: (pl && (coverUrl(pl.cover_path) ?? pl.thumb_url)) || thumb,
      });
    };
    const ctx = queue.value?.context;
    const cur = player.value?.current?.track.thumbnail?.url ?? null;
    if (ctx?.kind === "playlist") add("playlist", ctx.id, ctx.name, cur);
    else if (ctx?.kind === "album") add("album", ctx.id, ctx.title, cur);
    else if (ctx?.kind === "artist") add("artist", ctx.id, ctx.name, cur);
    for (const r of played() ?? []) add(r.kind, r.id, r.name, r.thumb_url);
    return tiles;
  };

  return (
    <section data-ui="view" data-view="home">
      <h1 class="visually-hidden">{t("nav.home")}</h1>
      {/* The app's name instead of "Good morning" (the user's request). */}
      <Dynamic component={slot("PageTitle")} text="Sonora" decorative />

      <Show when={sources().length > 1}>
        <fieldset data-ui="source-switch" aria-label={t("home.sourceLabel")}>
          <For each={sources()}>
            {(o) => (
              <button
                type="button"
                data-ui="source-option"
                aria-pressed={source() === o}
                onClick={() => chooseSource(o)}
              >
                {t(`home.source.${o}` as MessageKey)}
              </button>
            )}
          </For>
        </fieldset>
      </Show>

      <Show when={shows("sonora")}>
        <div data-ui="quick-grid">
          <QuickTile href="/liked" title={t("nav.liked")} thumb={null} icon="heart" />
          <For each={quick()}>
            {(p) => <QuickTile href={p.href} title={p.title} thumb={p.thumb} />}
          </For>
        </div>

        <Show when={empty() && !recent.loading && (mixes()?.length ?? 0) === 0}>
          <Dynamic
            component={slot("EmptyState")}
            title={t("home.emptyTitle")}
            message={t("home.emptyMessage")}
          >
            <Dynamic
              component={slot("Button")}
              variant="primary"
              onClick={() => navigate("/search")}
            >
              {t("nav.search")}
            </Dynamic>
          </Dynamic>
        </Show>

        {/* Discovery first (the listener's request): Discover Weekly and the
          Release Radar, then the DJ, then the daily and artist mixes. */}
        <Show when={!isWeb || (mixes()?.length ?? 0) > 0}>
          <Dynamic component={slot("ShelfRow")} title={t("home.mixes")} layout="row">
            <For each={discovery()}>{(m) => <LocalPlaylistCard playlist={m} />}</For>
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
            <For each={otherMixes()}>{(m) => <LocalPlaylistCard playlist={m} />}</For>
          </Dynamic>
        </Show>

        {/* Recommendations right after the mixes, before what already played. */}
        <ForYouShelves skip={["mixes"]} />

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
      </Show>

      {/* Spotify's home, as Spotify divides it (only with Spotify connected). */}
      <Show when={shows("spotify")}>
        <SpotifySections />
      </Show>

      {/* YouTube Music's own home shelves (only with its account connected:
          without it they'd be the country's generic charts). The web version
          has no mixes of its own yet, so it shows them below its home. */}
      <Show when={shows("ytm") || (isWeb && shows("sonora"))}>
        <For each={home()?.shelves ?? []}>
          {(shelf) => (
            <Dynamic component={slot("ShelfRow")} title={shelf.title} layout="row">
              <ShelfCards items={shelf.items} />
            </Dynamic>
          )}
        </For>
      </Show>
    </section>
  );
}
