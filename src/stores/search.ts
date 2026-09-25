// Search state: remote results (YouTube Music) plus instant local matches.
import { createStore, reconcile } from "solid-js/store";
import { ipc, type SearchFilter, type SearchPage, type ShelfItem, type Track } from "../ipc";

export type FilterTab = "all" | SearchFilter;

export const FILTERS: FilterTab[] = [
  "all",
  "songs",
  "videos",
  "albums",
  "artists",
  "community_playlists",
  "featured_playlists",
];

interface SearchState {
  query: string;
  filter: FilterTab;
  top: ShelfItem | null;
  items: ShelfItem[];
  continuation: string | null;
  local: Track[];
  loading: boolean;
  loadingMore: boolean;
  error: string | null;
}

const initial: SearchState = {
  query: "",
  filter: "all",
  top: null,
  items: [],
  continuation: null,
  local: [],
  loading: false,
  loadingMore: false,
  error: null,
};

const [search, setSearch] = createStore<SearchState>({ ...initial });

export { search };

let generation = 0;

export async function runSearch(query: string, filter: FilterTab) {
  const q = query.trim();
  const gen = ++generation;
  setSearch({ ...initial, query: q, filter, loading: q.length > 0 });
  if (!q) return;
  // Local matches first: they're instant.
  void ipc
    .libSearch(q, 5)
    .then((local) => gen === generation && setSearch("local", reconcile(local)))
    .catch(() => {});
  try {
    const page: SearchPage = await ipc.ytmSearch(q, filter === "all" ? null : filter);
    if (gen !== generation) return;
    setSearch({
      top: page.top,
      items: page.items,
      continuation: page.continuation,
      loading: false,
    });
  } catch (e) {
    if (gen !== generation) return;
    setSearch({ loading: false, error: e instanceof Error ? e.message : String(e) });
  }
}

/** Next page of a filtered search (infinite scroll). */
export async function loadMore() {
  if (search.loadingMore || !search.continuation || search.filter === "all") return;
  const gen = generation;
  setSearch("loadingMore", true);
  try {
    const page = await ipc.ytmSearch(search.query, search.filter, search.continuation);
    if (gen !== generation) return;
    setSearch({
      items: [...search.items, ...page.items],
      continuation: page.continuation,
      loadingMore: false,
    });
  } catch {
    if (gen === generation) setSearch({ loadingMore: false, continuation: null });
  }
}

export function tracksOf(items: ShelfItem[]): Track[] {
  return items.flatMap((i) => (i.type === "track" ? [i.item] : []));
}
