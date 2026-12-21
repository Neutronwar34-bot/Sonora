// YouTube Music for the web version: requests go through the site's /api/yt
// proxy and the answers are read by the desktop's Rust parsers compiled to
// WebAssembly (crates/ytm-wasm, built into web/ytm.wasm by `pnpm web:wasm`).
import type {
  Album,
  AlbumSummary,
  Artist,
  BrowseLink,
  HomePage,
  MoodSection,
  Playlist,
  PlaylistPage,
  SearchPage,
  Settings,
  Suggestions,
  WatchPlaylist,
  WatchSeed,
} from "../../src/ipc";
import wasmUrl from "../ytm.wasm?url";

interface Exports {
  memory: WebAssembly.Memory;
  alloc(len: number): number;
  dealloc(ptr: number, len: number): void;
  parse(ptr: number, len: number): bigint;
}

let exportsPromise: Promise<Exports> | null = null;

function wasm(): Promise<Exports> {
  exportsPromise ??= (async () => {
    const res = await fetch(wasmUrl);
    const { instance } = await WebAssembly.instantiate(await res.arrayBuffer(), {});
    return instance.exports as unknown as Exports;
  })();
  return exportsPromise;
}

/** Thrown when YouTube or the proxy fails; the command layer maps it to AppError. */
export class YtmError extends Error {
  constructor(
    message: string,
    readonly code: "network" | "internal" = "network",
  ) {
    super(message);
  }
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/** Runs a parser of crates/ytm-wasm over a raw Innertube answer. */
export async function parse<T>(kind: string, arg: string, raw: string): Promise<T> {
  const w = await wasm();
  const bytes = encoder.encode(`${kind}\n${arg}\n${raw}`);
  const ptr = w.alloc(bytes.length);
  new Uint8Array(w.memory.buffer, ptr, bytes.length).set(bytes);
  const packed = w.parse(ptr, bytes.length);
  const outPtr = Number(packed >> 32n);
  const outLen = Number(packed & 0xffffffffn);
  const text = decoder.decode(new Uint8Array(w.memory.buffer, outPtr, outLen));
  w.dealloc(outPtr, outLen);
  const answer = JSON.parse(text) as { ok?: T; err?: string; visitor?: string | null };
  if (answer.visitor && !visitor) setVisitor(answer.visitor);
  if (answer.err !== undefined) throw new YtmError(answer.err, "internal");
  return answer.ok as T;
}

export function defaultSettings(): Promise<Settings> {
  return parse<Settings>("settings_default", "", "");
}

// Continuation tokens only work with the visitor that got them (client.rs).
const VISITOR_KEY = "sonora-web:visitor";
let visitor: string | null =
  typeof localStorage !== "undefined" ? localStorage.getItem(VISITOR_KEY) : null;
function setVisitor(v: string) {
  visitor = v;
  try {
    localStorage.setItem(VISITOR_KEY, v);
  } catch {
    // Storage refused (private window): keep it for this visit only.
  }
}

let locale = { hl: "es", gl: "ES" };
export function setLocale(hl: string, gl: string): void {
  locale = { hl: hl || "es", gl: gl || "ES" };
}

/** Base of the API (same origin by default; `VITE_SONORA_API` for another host). */
const API = (import.meta.env.VITE_SONORA_API as string | undefined)?.replace(/\/$/, "") ?? "";

export function streamUrl(videoId: string): string {
  return `${API}/api/stream/${encodeURIComponent(videoId)}`;
}

async function post(endpoint: string, body: object, query: Record<string, string> = {}) {
  const params = new URLSearchParams({ ...locale, ...query });
  const headers: Record<string, string> = { "content-type": "application/json" };
  if (visitor) headers["x-goog-visitor-id"] = visitor;
  let res: Response;
  try {
    res = await fetch(`${API}/api/yt/${endpoint}?${params}`, {
      method: "POST",
      headers,
      body: JSON.stringify(body),
    });
  } catch (e) {
    throw new YtmError(`Sin conexión con el servidor de Sonora (${String(e)})`);
  }
  if (!res.ok) throw new YtmError(`YouTube Music respondió HTTP ${res.status}`);
  return res.text();
}

// Stale-while-revalidate is the desktop's; here a plain in-memory cache.
const cache = new Map<string, { at: number; ttl: number; value: unknown }>();
async function cached<T>(key: string, ttlS: number, fetcher: () => Promise<T>): Promise<T> {
  const k = `${locale.hl}:${locale.gl}:${key}`;
  const hit = cache.get(k);
  if (hit && Date.now() - hit.at < hit.ttl * 1000) return hit.value as T;
  const value = await fetcher();
  cache.set(k, { at: Date.now(), ttl: ttlS, value });
  if (cache.size > 200) cache.delete(cache.keys().next().value ?? "");
  return value;
}

const SEARCH_PARAMS: Record<string, string> = {
  songs: "EgWKAQIIAWoMEA4QChADEAQQCRAF",
  videos: "EgWKAQIQAWoMEA4QChADEAQQCRAF",
  albums: "EgWKAQIYAWoMEA4QChADEAQQCRAF",
  artists: "EgWKAQIgAWoMEA4QChADEAQQCRAF",
  community_playlists: "EgeKAQQoAEABagwQDhAKEAMQBBAJEAU%3D",
  featured_playlists: "EgeKAQQoADgBagwQDhAKEAMQBBAJEAU%3D",
};

export function search(
  query: string,
  filter: string | null,
  continuation: string | null,
): Promise<SearchPage> {
  const q = query.trim();
  const body: Record<string, string> = { query: q };
  const params = filter ? SEARCH_PARAMS[filter] : undefined;
  if (params) body.params = params;
  if (continuation) {
    return post("search", body, { ctoken: continuation, continuation, type: "next" }).then((raw) =>
      parse<SearchPage>("search_continuation", "", raw),
    );
  }
  return cached(`search:${filter ?? ""}:${q.toLowerCase()}`, 600, async () =>
    parse<SearchPage>("search", filter ? "1" : "0", await post("search", body)),
  );
}

export async function suggestions(input: string): Promise<Suggestions> {
  return parse("suggestions", "", await post("music/get_search_suggestions", { input }));
}

const browse = (body: object, query?: Record<string, string>) => post("browse", body, query);

export function artist(id: string): Promise<Artist> {
  return cached(`artist:${id}`, 24 * 3600, async () =>
    parse("artist", id, await browse({ browseId: id })),
  );
}

export function artistAlbums(link: BrowseLink): Promise<AlbumSummary[]> {
  return cached(`disco:${link.browse_id}:${link.params ?? ""}`, 24 * 3600, async () => {
    const body: Record<string, string> = { browseId: link.browse_id };
    if (link.params) body.params = link.params;
    return parse("discography", "", await browse(body));
  });
}

export function album(id: string): Promise<Album> {
  return cached(`album:${id}`, 24 * 3600, async () =>
    parse("album", id, await browse({ browseId: id })),
  );
}

export function playlist(rawId: string): Promise<Playlist> {
  const id = rawId.replace(/^VL/, "");
  return cached(`playlist:${id}`, 6 * 3600, async () =>
    parse("playlist", id, await browse({ browseId: `VL${id}` })),
  );
}

export async function playlistContinuation(token: string): Promise<PlaylistPage> {
  return parse("playlist_continuation", "", await browse({ continuation: token }));
}

export async function watch(
  seed: WatchSeed,
  radio: boolean,
  continuation: string | null,
): Promise<WatchPlaylist> {
  const body: Record<string, unknown> = {
    enablePersistentPlaylistPanel: true,
    isAudioOnly: true,
    tunerSettingValue: "AUTOMIX_SETTING_NORMAL",
  };
  if (seed.video_id) body.videoId = seed.video_id;
  const list =
    seed.playlist_id?.replace(/^VL/, "") ??
    (radio && seed.video_id ? `RDAMVM${seed.video_id}` : null);
  if (list) body.playlistId = list;
  const params = seed.params ?? (radio ? "wAEB" : null);
  if (params) body.params = params;
  if (continuation) {
    const raw = await post("next", body, { ctoken: continuation, continuation });
    return parse("watch_continuation", "", raw);
  }
  return parse("watch", "", await post("next", body));
}

const HOME_SHELVES = 8;

export function home(): Promise<HomePage> {
  return cached("home", 3600, async () => {
    const page = await parse<HomePage>("home", "", await browse({ browseId: "FEmusic_home" }));
    for (let i = 0; i < 2 && page.shelves.length < HOME_SHELVES && page.continuation; i++) {
      const token = page.continuation;
      page.continuation = null;
      try {
        const raw = await browse({}, { ctoken: token, continuation: token, type: "next" });
        const more = await parse<HomePage>("home_continuation", "", raw);
        for (const shelf of more.shelves) {
          if (!page.shelves.some((s) => s.title === shelf.title)) page.shelves.push(shelf);
        }
        page.continuation = more.continuation;
      } catch {
        break;
      }
    }
    return page;
  });
}

export function charts(): Promise<HomePage> {
  return cached("charts", 6 * 3600, async () =>
    parse(
      "home",
      "",
      await browse({ browseId: "FEmusic_charts", formData: { selectedValues: [locale.gl] } }),
    ),
  );
}

export function newReleases(): Promise<HomePage> {
  return cached("new_releases", 6 * 3600, async () =>
    parse("home", "", await browse({ browseId: "FEmusic_new_releases" })),
  );
}

export function moods(): Promise<MoodSection[]> {
  return cached("moods", 24 * 3600, async () =>
    parse("moods", "", await browse({ browseId: "FEmusic_moods_and_genres" })),
  );
}

export function moodPlaylists(params: string): Promise<HomePage> {
  return cached(`mood:${params}`, 24 * 3600, async () =>
    parse("home", "", await browse({ browseId: "FEmusic_moods_and_genres_category", params })),
  );
}

export interface YtLyrics {
  text: string;
  source: string | null;
}

export async function lyrics(browseId: string): Promise<YtLyrics | null> {
  return parse("lyrics", "", await browse({ browseId }));
}
