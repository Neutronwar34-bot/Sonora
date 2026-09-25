// Search view: filter tabs, local matches first, then YouTube Music results.
import { useNavigate, useSearchParams } from "@solidjs/router";
import { createEffect, For, Match, on, Show, Switch } from "solid-js";
import { Dynamic } from "solid-js/web";
import SearchBox from "../components/SearchBox";
import TrackList from "../components/TrackList";
import { playTracks } from "../hooks/trackActions";
import { type MessageKey, t } from "../i18n";
import type { ShelfItem } from "../ipc";
import { artistNames } from "../lib/format";
import { FILTERS, type FilterTab, loadMore, runSearch, search, tracksOf } from "../stores/search";
import { slot } from "../themes/registry";

const FILTER_LABELS: Record<FilterTab, MessageKey> = {
  all: "search.filter.all",
  songs: "search.filter.songs",
  videos: "search.filter.videos",
  albums: "search.filter.albums",
  artists: "search.filter.artists",
  community_playlists: "search.filter.communityPlaylists",
  featured_playlists: "search.filter.featuredPlaylists",
};

function isFilter(v: string | undefined): v is FilterTab {
  return !!v && (FILTERS as string[]).includes(v);
}

function Cards(props: { items: ShelfItem[] }) {
  const navigate = useNavigate();
  return (
    <For each={props.items}>
      {(it) => (
        <Switch>
          <Match when={it.type === "album" && it.item}>
            {(a) => (
              <Dynamic
                component={slot("AlbumCard")}
                id={a().id}
                title={a().title}
                subtitle={[a().year, artistNames(a())].filter(Boolean).join(" · ")}
                thumbUrl={a().thumbnail?.url ?? null}
                onOpen={() => navigate(`/album/${a().id}`)}
                onPlay={() => navigate(`/album/${a().id}`)}
              />
            )}
          </Match>
          <Match when={it.type === "artist" && it.item}>
            {(a) => (
              <Dynamic
                component={slot("ArtistCard")}
                id={a().id}
                title={a().name}
                subtitle={a().subscribers ?? t("view.artist")}
                thumbUrl={a().thumbnail?.url ?? null}
                onOpen={() => navigate(`/artist/${a().id}`)}
              />
            )}
          </Match>
          <Match when={it.type === "playlist" && it.item}>
            {(p) => (
              <Dynamic
                component={slot("PlaylistCard")}
                id={p().id}
                title={p().title}
                subtitle={p().author ?? t("view.playlist")}
                thumbUrl={p().thumbnail?.url ?? null}
                onOpen={() => navigate(`/playlist/${p().id}`)}
                onPlay={() => navigate(`/playlist/${p().id}`)}
              />
            )}
          </Match>
        </Switch>
      )}
    </For>
  );
}

export default function SearchView() {
  const [params, setParams] = useSearchParams<{ q?: string; f?: string }>();
  const filter = (): FilterTab => (isFilter(params.f) ? params.f : "all");

  createEffect(on([() => params.q ?? "", filter], ([q, f]) => void runSearch(q, f)));

  const context = () => ({ kind: "search" as const, query: search.query });
  const tracks = () => tracksOf(search.items);
  const cards = () => search.items.filter((i) => i.type !== "track");
  const topTrack = () => (search.top?.type === "track" ? search.top.item : null);

  return (
    <section data-ui="view" data-view="search">
      <h1 class="visually-hidden">{t("nav.search")}</h1>
      <div data-ui="search-header">
        <SearchBox
          value={params.q ?? ""}
          autofocus
          onSubmit={(q) => setParams({ q, f: params.f })}
        />
        <Show when={search.query}>
          <Dynamic
            component={slot("Tabs")}
            tabs={FILTERS.map((id) => ({ id, label: t(FILTER_LABELS[id]) }))}
            active={filter()}
            onChange={(id: string) => setParams({ q: params.q, f: id === "all" ? undefined : id })}
          />
        </Show>
      </div>

      <Show
        when={search.query}
        fallback={
          <Dynamic
            component={slot("EmptyState")}
            title={t("search.emptyTitle")}
            message={t("search.emptyMessage")}
          />
        }
      >
        <Show when={search.local.length > 0}>
          <h2 data-ui="section-title">{t("search.inLibrary")}</h2>
          <TrackList
            tracks={search.local}
            context={{ kind: "local" }}
            label={t("search.inLibrary")}
            header={false}
          />
        </Show>

        <Switch>
          <Match when={search.loading}>
            <Dynamic component={slot("Loading")} label={t("common.loading")} />
          </Match>
          <Match when={search.error}>
            <Dynamic
              component={slot("EmptyState")}
              title={t("errors.searchTitle")}
              message={t("errors.searchMessage")}
            />
          </Match>
          <Match when={!search.top && search.items.length === 0}>
            <Dynamic
              component={slot("EmptyState")}
              title={t("search.noResultsTitle", { query: search.query })}
              message={t("search.noResultsMessage")}
            />
          </Match>
          <Match when={true}>
            <Show when={search.top}>
              {(top) => (
                <div data-ui="top-result">
                  <h2 data-ui="section-title">{t("search.topResult")}</h2>
                  <Show
                    when={topTrack()}
                    fallback={
                      <div data-ui="shelf-items">
                        <Cards items={[top()]} />
                      </div>
                    }
                  >
                    {(tr) => (
                      <button
                        type="button"
                        data-ui="top-track"
                        onClick={() => void playTracks(context(), [tr()], 0)}
                      >
                        <Dynamic
                          component={slot("CoverArt")}
                          url={tr().thumbnail?.url ?? null}
                          size={96}
                          alt=""
                        />
                        <span data-ui="title-stack">
                          <span data-ui="top-title">{tr().title}</span>
                          <span data-ui="track-artists">{artistNames(tr())}</span>
                        </span>
                      </button>
                    )}
                  </Show>
                </div>
              )}
            </Show>
            <Show when={tracks().length > 0}>
              <h2 data-ui="section-title">
                {t(filter() === "videos" ? "search.filter.videos" : "search.filter.songs")}
              </h2>
              <TrackList
                tracks={tracks()}
                context={context()}
                label={t("search.results")}
                onEndReached={() => void loadMore()}
              />
            </Show>
            <Show when={cards().length > 0}>
              <div data-ui="shelf-items">
                <Cards items={cards()} />
              </div>
            </Show>
            <Show when={search.loadingMore}>
              <Dynamic component={slot("Loading")} label={t("common.loading")} />
            </Show>
            <Show when={search.continuation && cards().length > 0 && !search.loadingMore}>
              <Dynamic component={slot("Button")} onClick={() => void loadMore()}>
                {t("common.loadMore")}
              </Dynamic>
            </Show>
          </Match>
        </Switch>
      </Show>
    </section>
  );
}
