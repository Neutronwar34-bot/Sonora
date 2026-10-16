// History: listening (newest first, loaded in pages) and searches (open
// again, forget one or clear them all).
import { useNavigate, useSearchParams } from "@solidjs/router";
import { createResource, createSignal, For, onCleanup, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { Icon } from "../components/Icon";
import TrackList from "../components/TrackList";
import { t } from "../i18n";
import { ipc, type PlayEntry } from "../ipc";
import { player } from "../stores/player";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";

const PAGE = 500;

function Listening() {
  const [pages, setPages] = createSignal(1);
  const [done, setDone] = createSignal(false);
  const load = async (): Promise<PlayEntry[]> => {
    const out: PlayEntry[] = [];
    for (let i = 0; i < pages(); i++) {
      const page = await ipc.libRecentPlays(i * PAGE, PAGE);
      out.push(...page);
      if (page.length < PAGE) {
        setDone(true);
        break;
      }
    }
    return out;
  };
  const [plays, { refetch }] = createResource(pages, () => load().catch(() => []));
  // A new track starting means a new history row soon: refresh lazily.
  let last = player.value?.current?.track.video_id;
  const timer = setInterval(() => {
    const now = player.value?.current?.track.video_id;
    if (now !== last) {
      last = now;
      void refetch();
    }
  }, 5000);
  onCleanup(() => clearInterval(timer));

  return (
    <Show
      when={(plays() ?? []).length > 0 || plays.loading}
      fallback={
        <Dynamic
          component={slot("EmptyState")}
          title={t("history.emptyTitle")}
          message={t("history.emptyMessage")}
        />
      }
    >
      <TrackList
        tracks={(plays() ?? []).map((p) => p.track)}
        context={{ kind: "tracks" }}
        label={t("nav.history")}
      />
      <Show when={!done() && (plays() ?? []).length >= PAGE * pages()}>
        <Dynamic component={slot("Button")} onClick={() => setPages((n) => n + 1)}>
          {t("history.loadMore")}
        </Dynamic>
      </Show>
    </Show>
  );
}

function Searches() {
  const navigate = useNavigate();
  const [list, { refetch }] = createResource(() =>
    ipc.searchHistoryList("", 200).catch(() => [] as string[]),
  );
  const forget = async (q: string) => {
    await ipc.searchHistoryRemove(q).catch(() => undefined);
    void refetch();
  };
  const clearAll = async () => {
    try {
      await ipc.searchHistoryClear();
      showToast(t("history.searchesCleared"), "success");
    } catch {
      showToast(t("errors.saveFailed"), "error");
    }
    void refetch();
  };
  return (
    <Show
      when={(list() ?? []).length > 0}
      fallback={
        <Dynamic
          component={slot("EmptyState")}
          title={t("history.noSearchesTitle")}
          message={t("history.noSearchesMessage")}
        />
      }
    >
      <div data-ui="toolbar" data-align="end">
        <Dynamic component={slot("Button")} variant="ghost" onClick={() => void clearAll()}>
          {t("history.clearSearches")}
        </Dynamic>
      </div>
      <ul data-ui="search-history">
        <For each={list()}>
          {(q) => (
            <li>
              <button
                type="button"
                data-ui="search-history-query"
                onClick={() => navigate(`/search?q=${encodeURIComponent(q)}`)}
              >
                <Icon name="history" size={16} />
                {q}
              </button>
              <button
                type="button"
                data-ui="icon-button"
                aria-label={t("search.forget", { query: q })}
                title={t("search.forget", { query: q })}
                onClick={() => void forget(q)}
              >
                <Icon name="close" size={16} />
              </button>
            </li>
          )}
        </For>
      </ul>
    </Show>
  );
}

export default function HistoryView() {
  const [params, setParams] = useSearchParams<{ tab?: string }>();
  const tab = () => (params.tab === "searches" ? "searches" : "listening");
  return (
    <section data-ui="view" data-view="history">
      <Dynamic component={slot("PageTitle")} text={t("nav.history")} />
      <Dynamic
        component={slot("Tabs")}
        tabs={[
          { id: "listening", label: t("history.tab.listening") },
          { id: "searches", label: t("history.tab.searches") },
        ]}
        active={tab()}
        onChange={(id: string) => setParams({ tab: id === "searches" ? id : undefined })}
      />
      <div data-ui="tab-panel">
        <Show when={tab() === "listening"} fallback={<Searches />}>
          <Listening />
        </Show>
      </div>
    </section>
  );
}
