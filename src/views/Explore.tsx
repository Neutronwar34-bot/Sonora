// Explore (docs/specs/discovery.md): charts for the Region country, moods
// and genres (a category opens its playlists), and new releases.
import { A, useParams, useSearchParams } from "@solidjs/router";
import { createResource, For, type JSX, Match, Show, Switch } from "solid-js";
import { Dynamic } from "solid-js/web";
import { ShelfCards } from "../components/Cards";
import ForYouShelves from "../components/ForYouShelves";
import { t } from "../i18n";
import { type HomePage, ipc } from "../ipc";
import { orderByTaste } from "../lib/genres";
import { slot } from "../themes/registry";

const TABS = ["for_you", "charts", "moods", "releases"] as const;
type Tab = (typeof TABS)[number];

/** A catalog page: loading, error with retry, or its shelves. */
function Shelves(p: {
  page: () => HomePage | null | undefined;
  loading: boolean;
  retry: () => void;
}) {
  return (
    <Switch>
      <Match when={p.loading && !p.page()}>
        <Dynamic component={slot("Loading")} label={t("common.loading")} />
      </Match>
      <Match when={!p.page()}>
        <Dynamic
          component={slot("EmptyState")}
          title={t("explore.errorTitle")}
          message={t("explore.errorMessage")}
        >
          <Dynamic component={slot("Button")} onClick={p.retry}>
            {t("common.retry")}
          </Dynamic>
        </Dynamic>
      </Match>
      <Match when={p.page()}>
        {(page) => (
          <For each={page().shelves}>
            {(shelf) => (
              <Dynamic component={slot("ShelfRow")} title={shelf.title} layout="row">
                <ShelfCards items={shelf.items} />
              </Dynamic>
            )}
          </For>
        )}
      </Match>
    </Switch>
  );
}

function catalog(fetch: () => Promise<HomePage>) {
  const [page, { refetch }] = createResource(() => fetch().catch(() => null));
  return (): JSX.Element => (
    <Shelves page={page} loading={page.loading} retry={() => void refetch()} />
  );
}

/** Mood and genre tiles (also the start screen of Search). */
export function Moods() {
  const [moods, { refetch }] = createResource(() => ipc.ytmMoodCategories().catch(() => null));
  const [genres] = createResource(() => ipc.tasteGenres().catch(() => []));
  return (
    <Switch>
      <Match when={moods.loading && !moods()}>
        <Dynamic component={slot("Loading")} label={t("common.loading")} />
      </Match>
      <Match when={!moods()}>
        <Dynamic
          component={slot("EmptyState")}
          title={t("explore.errorTitle")}
          message={t("explore.errorMessage")}
        >
          <Dynamic component={slot("Button")} onClick={() => void refetch()}>
            {t("common.retry")}
          </Dynamic>
        </Dynamic>
      </Match>
      <Match when={moods()}>
        {(sections) => (
          <For each={sections()}>
            {(s) => (
              <section data-ui="mood-section" aria-label={s.title}>
                <h2 data-ui="section-title">{s.title}</h2>
                <ul data-ui="mood-grid">
                  <For each={orderByTaste(s.categories, genres() ?? [])}>
                    {(c) => (
                      <li>
                        <A
                          data-ui="mood-tile"
                          href={`/explore/mood/${encodeURIComponent(c.params)}?title=${encodeURIComponent(c.title)}`}
                          style={c.color ? { "--mood-color": c.color } : undefined}
                        >
                          {c.title}
                        </A>
                      </li>
                    )}
                  </For>
                </ul>
              </section>
            )}
          </For>
        )}
      </Match>
    </Switch>
  );
}

export default function ExploreView() {
  const [params, setParams] = useSearchParams<{ tab?: string }>();
  const tab = (): Tab =>
    (TABS as readonly string[]).includes(params.tab ?? "") ? (params.tab as Tab) : "for_you";
  const Charts = catalog(ipc.ytmCharts);
  const Releases = catalog(ipc.ytmNewReleases);
  return (
    <section data-ui="view" data-view="explore">
      <Dynamic component={slot("PageTitle")} text={t("nav.explore")} />
      <Dynamic
        component={slot("Tabs")}
        tabs={TABS.map((id) => ({ id, label: t(`explore.tab.${id}`) }))}
        active={tab()}
        onChange={(id: string) => setParams({ tab: id === "for_you" ? undefined : id })}
      />
      <div data-ui="tab-panel">
        <Show when={tab() === "for_you"}>
          <ForYouShelves empty />
        </Show>
        <Show when={tab() === "charts"}>
          <Charts />
        </Show>
        <Show when={tab() === "moods"}>
          <Moods />
        </Show>
        <Show when={tab() === "releases"}>
          <Releases />
        </Show>
      </div>
    </section>
  );
}

/** Playlists of one mood or genre (`/explore/mood/:params?title=`). */
export function MoodView() {
  const route = useParams<{ params: string }>();
  const [search] = useSearchParams<{ title?: string }>();
  const [page, { refetch }] = createResource(
    () => route.params,
    (p) => ipc.ytmMoodPlaylists(decodeURIComponent(p)).catch(() => null),
  );
  return (
    <section data-ui="view" data-view="mood">
      <p data-ui="eyebrow">
        <A href="/explore?tab=moods">{t("explore.tab.moods")}</A>
      </p>
      <Dynamic component={slot("PageTitle")} text={search.title ?? t("nav.explore")} />
      <Shelves page={page} loading={page.loading} retry={() => void refetch()} />
    </section>
  );
}
