// Persistent data of the web version (the desktop's SQLite): one IndexedDB
// store of named documents, all loaded at start and written back with a short
// debounce. The web library is small (one person's likes and playlists), so
// keeping it in memory is cheaper than querying per view.
import type {
  AlbumSummary,
  ArtistSummary,
  PlayEntry,
  PlaylistFolder,
  PlaylistInfo,
  PlaylistItem,
  RecentContext,
  Settings,
  Track,
} from "../../src/ipc";

export interface LikedTrack {
  track: Track;
  liked_at: number;
}

export interface StoredPlaylist {
  info: PlaylistInfo;
  items: PlaylistItem[];
}

export interface Data {
  settings: Settings | null;
  likes: LikedTrack[];
  playlists: StoredPlaylist[];
  folders: PlaylistFolder[];
  history: PlayEntry[];
  albums: AlbumSummary[];
  artists: ArtistSummary[];
  hiddenTracks: { id: string; title: string; artist: string }[];
  hiddenArtists: string[];
  hideExplicit: boolean;
  flags: Record<string, string>;
  searches: { query: string; at: number }[];
  contexts: RecentContext[];
  lyricsOffsets: Record<string, number>;
  /** Player state restored paused on the next visit. */
  session: unknown;
  nextItemId: number;
}

const EMPTY: Data = {
  settings: null,
  likes: [],
  playlists: [],
  folders: [],
  history: [],
  albums: [],
  artists: [],
  hiddenTracks: [],
  hiddenArtists: [],
  hideExplicit: false,
  flags: {},
  searches: [],
  contexts: [],
  lyricsOffsets: {},
  session: null,
  nextItemId: 1,
};

export const data: Data = structuredClone(EMPTY);

const DB = "sonora-web";
const STORE = "docs";
let db: IDBDatabase | null = null;

function open(): Promise<IDBDatabase | null> {
  if (typeof indexedDB === "undefined") return Promise.resolve(null);
  return new Promise((resolve) => {
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE);
    req.onsuccess = () => resolve(req.result);
    // Private windows may refuse storage: the web still works, unsaved.
    req.onerror = () => resolve(null);
  });
}

let loaded: Promise<void> | null = null;

/** Loads every document once; later calls share the same promise. */
export function ready(): Promise<void> {
  loaded ??= (async () => {
    db = await open();
    if (!db) return;
    const tx = db.transaction(STORE, "readonly");
    const store = tx.objectStore(STORE);
    await Promise.all(
      (Object.keys(EMPTY) as (keyof Data)[]).map(
        (key) =>
          new Promise<void>((resolve) => {
            const req = store.get(key);
            req.onsuccess = () => {
              if (req.result !== undefined)
                (data as unknown as Record<string, unknown>)[key] = req.result;
              resolve();
            };
            req.onerror = () => resolve();
          }),
      ),
    );
  })();
  return loaded;
}

const dirty = new Set<keyof Data>();
let timer: ReturnType<typeof setTimeout> | null = null;

/** Marks documents changed; they are written within 400 ms. */
export function save(...keys: (keyof Data)[]): void {
  for (const k of keys) dirty.add(k);
  if (timer) return;
  timer = setTimeout(flush, 400);
}

export function flush(): void {
  timer = null;
  if (!db || dirty.size === 0) return;
  const tx = db.transaction(STORE, "readwrite");
  const store = tx.objectStore(STORE);
  for (const key of dirty) store.put(structuredClone(data[key]), key);
  dirty.clear();
}

if (typeof window !== "undefined") {
  window.addEventListener("pagehide", flush);
}
