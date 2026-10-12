// Search state: remote results (YouTube Music) plus instant local matches.
import { createStore, reconcile } from "solid-js/store";
import {
  ipc,
  type SearchBoost,
  type SearchFilter,
  type SearchPage,
  type ShelfItem,
  type Track,
} from "../ipc";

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
    // The smart part comes after (T5.42): songs YouTube Music missed or
    // ranked low ("me matas" → Morat's "Me Mata"), merged in when ready.
    if (filter === "all" || filter === "songs") {
      void ipc
        .ytmSearchBoost(q)
        .then((boost) => gen === generation && applyBoost(boost))
        .catch(() => {});
    }
  } catch (e) {
    if (gen !== generation) return;
    setSearch({ loading: false, error: e instanceof Error ? e.message : String(e) });
  }
}

/** Puts the smart search's songs first (and its top result, if any). */
export function applyBoost(boost: SearchBoost) {
  if (!boost.top && boost.songs.length === 0) return;
  const top = boost.top ? ({ type: "track", item: boost.top } as ShelfItem) : search.top;
  const topId = top?.type === "track" ? top.item.video_id : null;
  const first = boost.songs.filter((t) => t.video_id !== topId);
  const moved = new Set(first.map((t) => t.video_id));
  // The plain top result, replaced, stays as the first plain song.
  const oldTop = boost.top && search.top?.type === "track" ? [search.top] : [];
  const rest = [...oldTop, ...search.items].filter(
    (i) => i.type !== "track" || (!moved.has(i.item.video_id) && i.item.video_id !== topId),
  );
  setSearch({
    top,
    items: [...first.map((item) => ({ type: "track", item }) as ShelfItem), ...rest],
  });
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
