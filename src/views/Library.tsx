// Library: tabs for playlists, saved albums, followed artists and songs
// (songs are loaded by ranges, with sort and filters).
import { useNavigate, useSearchParams } from "@solidjs/router";
import { createEffect, createSignal, For, on, onCleanup, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { AlbumCard, ArtistCard } from "../components/Cards";
import DuplicatePlaylists from "../components/DuplicatePlaylists";
import LibrarySourceSwitch, { originLabel } from "../components/LibrarySourceSwitch";
import { exportAllPlaylists, importPlaylistFile } from "../components/PlaylistTools";
import TrackList from "../components/TrackList";
import { createRangeList } from "../hooks/rangeList";
import { defaultPlaylistName, playFromSlice, playPlaylist } from "../hooks/trackActions";
import { type MessageKey, t } from "../i18n";
import { ipc, type TrackFilter, type TrackSortKey } from "../ipc";
import { filterByQuery } from "../lib/fuzzy";
import { coverUrl } from "../lib/images";
import { createPlaylist, library, libraryReady, onLibraryChanged } from "../stores/library";
import { slot } from "../themes/registry";

const TABS = ["playlists", "albums", "artists", "songs"] as const;
type Tab = (typeof TABS)[number];

const SORTS: { key: TrackSortKey; label: MessageKey; descending: boolean }[] = [
  { key: "added", label: "library.sort.added", descending: true },
  { key: "title", label: "library.sort.title", descending: false },
  { key: "artist", label: "library.sort.artist", descending: false },
  { key: "album", label: "library.sort.album", descending: false },
  { key: "duration", label: "library.sort.duration", descending: false },
  { key: "plays", label: "library.sort.plays", descending: true },
];

/** How the playlists are listed (Spotify's library sorts). */
const PLAYLIST_SORTS = ["custom", "recent", "alpha"] as const;
type PlaylistSort = (typeof PLAYLIST_SORTS)[number];

function Playlists() {
  const navigate = useNavigate();
  const [query, setQuery] = createSignal("");
  const [sort, setSort] = createSignal<PlaylistSort>("custom");
  const shown = () => {
    const q = query().trim();
    if (q) return filterByQuery(library.playlists, (p) => p.name, q);
    const list = [...library.playlists];
    if (sort() === "recent") list.sort((a, b) => b.updated_at - a.updated_at);
    if (sort() === "alpha") list.sort((a, b) => a.name.localeCompare(b.name));
    return list;
  };
  const create = async () => {
    const info = await createPlaylist(defaultPlaylistName());
    navigate(`/playlist/${info.id}?edit=1`);
  };
  return (
    <>
      <DuplicatePlaylists />
      <div data-ui="toolbar">
        <Dynamic component={slot("Button")} variant="primary" onClick={() => void create()}>
          {t("playlist.new")}
        </Dynamic>
        <Dynamic component={slot("Button")} onClick={() => void importPlaylistFile()}>
          {t("import.button")}
        </Dynamic>
        <Dynamic
          component={slot("Button")}
          variant="ghost"
          onClick={() => void exportAllPlaylists("json")}
        >
          {t("export.all")}
        </Dynamic>
      </div>
      <div data-ui="toolbar">
        <input
          data-ui="input"
          type="search"
          placeholder={t("library.searchPlaylists")}
          aria-label={t("library.searchPlaylists")}
          value={query()}
          onInput={(e) => setQuery(e.currentTarget.value)}
        />
        <label data-ui="select-field">
          <span class="visually-hidden">{t("library.sortBy")}</span>
          <select
            data-ui="select"
            value={sort()}
            disabled={query().trim() !== ""}
            onChange={(e) => setSort(e.currentTarget.value as PlaylistSort)}
          >
            <For each={PLAYLIST_SORTS}>
              {(s) => <option value={s}>{t(`library.plSort.${s}` as MessageKey)}</option>}
            </For>
          </select>
        </label>
      </div>
      <Show
        when={shown().length > 0 || !query().trim()}
        fallback={
          <Dynamic
            component={slot("EmptyState")}
            title={t("playlist.noMatchTitle")}
            message={t("library.noPlaylistMatch", { query: query().trim() })}
          />
        }
      >
        <div data-ui="shelf-items">
          <Show when={!query().trim()}>
            <Dynamic
              component={slot("PlaylistCard")}
              id="liked"
              title={t("nav.liked")}
              subtitle={t("library.likedCard")}
              thumbUrl={null}
              onOpen={() => navigate("/liked")}
              onPlay={() => navigate("/liked")}
            />
          </Show>
          <For each={shown()}>
            {(p) => (
              <Dynamic
                component={slot("PlaylistCard")}
                id={p.id}
                title={p.name}
                subtitle={[
                  t("page.songs", { count: p.track_count }),
                  ...p.origins.filter((o) => o !== "sonora").map(originLabel),
                ].join(" · ")}
                thumbUrl={coverUrl(p.cover_path) ?? p.thumb_url}
                onOpen={() => navigate(`/playlist/${p.id}`)}
                onPlay={() => void playPlaylist(p.id)}
              />
            )}
          </For>
        </div>
      </Show>
    </>
  );
}

function Songs() {
  const [sortIndex, setSortIndex] = createSignal(0);
  const [text, setText] = createSignal("");
  const [downloaded, setDownloaded] = createSignal(false);
  const [likedOnly, setLikedOnly] = createSignal(false);
  const [localOnly, setLocalOnly] = createSignal(false);
  const filter = (): TrackFilter => ({
    liked: likedOnly(),
    downloaded: downloaded(),
    local: localOnly(),
    artist_id: null,
    album_id: null,
    text: text().trim() || null,
  });
  const sort = () => {
    const s = SORTS[sortIndex()] ?? SORTS[0];
    return { key: s.key, descending: s.descending };
  };
  const list = createRangeList(
    () => ipc.libTracksCount(filter()),
    (offset, limit) => ipc.libTracksRange(filter(), sort(), offset, limit),
  );
  // Reload on any filter/sort change (text is debounced).
  let timer: ReturnType<typeof setTimeout> | undefined;
  createEffect(
    on([sortIndex, downloaded, likedOnly, localOnly, text], () => {
      clearTimeout(timer);
      timer = setTimeout(() => void list.reload(), 120);
    }),
  );
  onCleanup(() => clearTimeout(timer));
  onCleanup(onLibraryChanged((e) => e.scope !== "playlists" && void list.reload()));

  const context = { kind: "local" as const };
  return (
    <>
      <div data-ui="toolbar">
        <input
          data-ui="input"
          type="search"
          placeholder={t("library.filterPlaceholder")}
          aria-label={t("library.filterPlaceholder")}
          value={text()}
          onInput={(e) => setText(e.currentTarget.value)}
        />
        <label data-ui="select-field">
          <span class="visually-hidden">{t("library.sortBy")}</span>
          <select
            data-ui="select"
            value={sortIndex()}
            onChange={(e) => setSortIndex(Number(e.currentTarget.value))}
          >
            <For each={SORTS}>{(s, i) => <option value={i()}>{t(s.label)}</option>}</For>
          </select>
        </label>
        <label data-ui="check">
          <input
            type="checkbox"
            checked={likedOnly()}
            onChange={(e) => setLikedOnly(e.currentTarget.checked)}
          />
          {t("library.onlyLiked")}
        </label>
        <label data-ui="check">
          <input
            type="checkbox"
            checked={downloaded()}
            onChange={(e) => setDownloaded(e.currentTarget.checked)}
          />
          {t("library.onlyDownloaded")}
        </label>
        <label data-ui="check">
          <input
            type="checkbox"
            checked={localOnly()}
            onChange={(e) => setLocalOnly(e.currentTarget.checked)}
          />
          {t("library.onlyLocal")}
        </label>
        <span data-ui="toolbar-count">{t("page.songs", { count: list.count() })}</span>
      </div>
      <Show
        when={!list.loaded() || list.count() > 0}
        fallback={
          <Dynamic
            component={slot("EmptyState")}
            title={t("library.songsEmptyTitle")}
            message={t("library.songsEmptyMessage")}
          />
        }
      >
        <TrackList
          tracks={list.rows()}
          context={context}
          label={t("library.tab.songs")}
          onRangeChange={list.onRange}
          loadRows={list.loadRows}
          onPlayIndex={(i) => void playFromSlice(context, list.slice, list.count(), i, "row")}
        />
      </Show>
    </>
  );
}

export default function LibraryView() {
  const [params, setParams] = useSearchParams<{ tab?: string }>();
  const tab = (): Tab =>
    (TABS as readonly string[]).includes(params.tab ?? "") ? (params.tab as Tab) : "playlists";
  return (
    <section data-ui="view" data-view="library">
      <div data-ui="view-heading">
        <Dynamic component={slot("PageTitle")} text={t("nav.library")} />
        <LibrarySourceSwitch />
      </div>
      <Dynamic
        component={slot("Tabs")}
        tabs={TABS.map((id) => ({ id, label: t(`library.tab.${id}`) }))}
        active={tab()}
        onChange={(id: string) => setParams({ tab: id === "playlists" ? undefined : id })}
      />
      <div data-ui="tab-panel">
        {/* Opened before the library finished loading: say so, not black. */}
        <Show when={!libraryReady() && tab() !== "songs"}>
          <Dynamic component={slot("Loading")} label={t("common.loading")} />
        </Show>
        <Show when={tab() === "playlists" && libraryReady()}>
          <Playlists />
        </Show>
        <Show when={tab() === "albums" && libraryReady()}>
          <Show
            when={library.albums.length > 0}
            fallback={
              <Dynamic
                component={slot("EmptyState")}
                title={t("library.albumsEmptyTitle")}
                message={t("library.albumsEmptyMessage")}
              />
            }
          >
            <div data-ui="shelf-items">
              <For each={library.albums}>{(a) => <AlbumCard album={a} />}</For>
            </div>
          </Show>
        </Show>
        <Show when={tab() === "artists" && libraryReady()}>
          <Show
            when={library.artists.length > 0}
            fallback={
              <Dynamic
                component={slot("EmptyState")}
                title={t("library.artistsEmptyTitle")}
                message={t("library.artistsEmptyMessage")}
              />
            }
          >
            <div data-ui="shelf-items">
              <For each={library.artists}>{(a) => <ArtistCard artist={a} />}</For>
            </div>
          </Show>
        </Show>
        <Show when={tab() === "songs"}>
          <Songs />
        </Show>
      </div>
    </section>
  );
}
