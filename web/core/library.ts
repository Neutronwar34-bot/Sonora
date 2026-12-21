// Library of the web version (likes, playlists, history, saved albums and
// followed artists), kept in IndexedDB (store.ts). Same commands and events
// as crates/library on the desktop, for one listener's library.
import type {
  AlbumSummary,
  ArtistSummary,
  Hidden,
  LibraryScope,
  PlayContext,
  PlayEntry,
  PlaylistInfo,
  PlaylistItem,
  RecentContext,
  Track,
  TrackFilter,
  TrackSort,
} from "../../src/ipc";
import { emitBus } from "./bus";
import { data, type StoredPlaylist, save } from "./store";

const now = () => Math.floor(Date.now() / 1000);

function changed(scope: LibraryScope, playlistId: string | null = null) {
  emitBus("library-changed", { scope, playlist_id: playlistId });
}

export class LibError extends Error {
  constructor(
    message: string,
    readonly code: "not_found" | "invalid_input" = "not_found",
  ) {
    super(message);
  }
}

// --- Likes -------------------------------------------------------------------

export function likedIds(): string[] {
  return data.likes.map((l) => l.track.video_id);
}

export function setLiked(tracks: Track[], liked: boolean): number {
  const have = new Set(likedIds());
  let n = 0;
  if (liked) {
    const at = now();
    for (const t of tracks) {
      if (have.has(t.video_id)) continue;
      have.add(t.video_id);
      data.likes.unshift({ track: t, liked_at: at });
      n++;
    }
  } else {
    const drop = new Set(tracks.map((t) => t.video_id));
    const before = data.likes.length;
    data.likes = data.likes.filter((l) => !drop.has(l.track.video_id));
    n = before - data.likes.length;
  }
  if (n > 0) {
    save("likes");
    changed("likes");
  }
  return n;
}

// --- Track lists (Liked, Library) ----------------------------------------------

/** Every track the library knows: likes first, then playlists and history. */
function allTracks(): Track[] {
  const seen = new Set<string>();
  const out: Track[] = [];
  const add = (t: Track) => {
    if (seen.has(t.video_id)) return;
    seen.add(t.video_id);
    out.push(t);
  };
  for (const l of data.likes) add(l.track);
  for (const p of data.playlists) for (const i of p.items) add(i.track);
  for (const h of data.history) add(h.track);
  return out;
}

const norm = (s: string) =>
  s
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();

function matches(t: Track, text: string): boolean {
  const hay = norm(`${t.title} ${t.artists.map((a) => a.name).join(" ")} ${t.album?.title ?? ""}`);
  return norm(text)
    .split(/\s+/)
    .filter(Boolean)
    .every((w) => hay.includes(w));
}

function filtered(filter: TrackFilter): { track: Track; added: number }[] {
  let rows: { track: Track; added: number }[] = filter.liked
    ? data.likes.map((l) => ({ track: l.track, added: l.liked_at }))
    : allTracks().map((t) => ({ track: t, added: 0 }));
  if (filter.downloaded || filter.local) return [];
  if (filter.artist_id)
    rows = rows.filter((r) => r.track.artists.some((a) => a.id === filter.artist_id));
  if (filter.album_id) rows = rows.filter((r) => r.track.album?.id === filter.album_id);
  if (filter.text) {
    const text = filter.text;
    rows = rows.filter((r) => matches(r.track, text));
  }
  return rows;
}

function playCounts(): Map<string, number> {
  const m = new Map<string, number>();
  for (const h of data.history) m.set(h.track.video_id, (m.get(h.track.video_id) ?? 0) + 1);
  return m;
}

export function tracksCount(filter: TrackFilter): number {
  return filtered(filter).length;
}

export function tracksRange(
  filter: TrackFilter,
  sort: TrackSort,
  offset: number,
  limit: number,
): Track[] {
  const rows = filtered(filter);
  const plays = sort.key === "plays" ? playCounts() : null;
  const key = (r: { track: Track; added: number }): string | number => {
    switch (sort.key) {
      case "title":
        return norm(r.track.title);
      case "artist":
        return norm(r.track.artists[0]?.name ?? "");
      case "album":
        return norm(r.track.album?.title ?? "");
      case "duration":
        return r.track.duration_ms ?? 0;
      case "plays":
        return plays?.get(r.track.video_id) ?? 0;
      default:
        return r.added;
    }
  };
  const dir = sort.descending ? -1 : 1;
  rows.sort((a, b) => {
    const ka = key(a);
    const kb = key(b);
    return (ka < kb ? -1 : ka > kb ? 1 : 0) * dir;
  });
  return rows.slice(offset, offset + limit).map((r) => r.track);
}

export function search(query: string, limit: number): Track[] {
  return allTracks()
    .filter((t) => matches(t, query))
    .slice(0, limit);
}

// --- Playlists -----------------------------------------------------------------

function info(p: StoredPlaylist): PlaylistInfo {
  const first = p.items[0]?.track.thumbnail?.url ?? null;
  return {
    ...p.info,
    thumb_url: first,
    track_count: p.items.length,
    duration_ms: p.items.reduce((s, i) => s + (i.track.duration_ms ?? 0), 0),
  };
}

function get(id: string): StoredPlaylist {
  const p = data.playlists.find((x) => x.info.id === id);
  if (!p) throw new LibError("Playlist no encontrada");
  return p;
}

export function playlists(): PlaylistInfo[] {
  return data.playlists.map(info);
}

export function playlistGet(id: string): PlaylistInfo {
  return info(get(id));
}

function items(tracks: Track[]): PlaylistItem[] {
  const at = now();
  return tracks.map((track) => ({ item_id: data.nextItemId++, track, added_at: at }));
}

export function playlistCreate(
  name: string,
  description: string | null,
  tracks: Track[],
  remote: string | null = null,
): PlaylistInfo {
  const t = now();
  const p: StoredPlaylist = {
    info: {
      id: crypto.randomUUID(),
      name: name.trim() || "Playlist",
      description,
      cover_path: null,
      thumb_url: null,
      pinned: false,
      track_count: 0,
      duration_ms: 0,
      remote_ytm_id: remote,
      keep_downloaded: false,
      system: null,
      folder_id: null,
      smart: null,
      origins: remote ? ["ytm"] : ["sonora"],
      created_at: t,
      updated_at: t,
    },
    items: items(tracks),
  };
  data.playlists.unshift(p);
  save("playlists", "nextItemId");
  changed("playlists");
  return info(p);
}

function touch(p: StoredPlaylist, scope: LibraryScope = "playlist_items") {
  p.info.updated_at = now();
  save("playlists", "nextItemId");
  changed(scope, p.info.id);
  if (scope === "playlist_items") changed("playlists");
}

export const playlist = {
  update(id: string, name: string | null, description: string | null) {
    const p = get(id);
    if (name !== null) p.info.name = name.trim() || p.info.name;
    if (description !== null) p.info.description = description || null;
    touch(p, "playlists");
  },
  setPinned(id: string, pinned: boolean) {
    const p = get(id);
    p.info.pinned = pinned;
    touch(p, "playlists");
  },
  delete(id: string) {
    data.playlists = data.playlists.filter((p) => p.info.id !== id);
    save("playlists");
    changed("playlists");
  },
  duplicate(id: string, name: string): PlaylistInfo {
    const p = get(id);
    return playlistCreate(
      name,
      p.info.description,
      p.items.map((i) => i.track),
    );
  },
  move(id: string, prev: string | null, next: string | null) {
    const p = get(id);
    data.playlists = data.playlists.filter((x) => x !== p);
    let at = data.playlists.length;
    if (next) at = data.playlists.findIndex((x) => x.info.id === next);
    else if (prev) at = data.playlists.findIndex((x) => x.info.id === prev) + 1;
    data.playlists.splice(at < 0 ? data.playlists.length : at, 0, p);
    save("playlists");
    changed("playlists");
  },
  items(id: string, offset: number, limit: number): PlaylistItem[] {
    return get(id).items.slice(offset, offset + Math.min(limit, 500));
  },
  add(id: string, tracks: Track[], index: number | null): number {
    const p = get(id);
    const add = items(tracks);
    p.items.splice(index ?? p.items.length, 0, ...add);
    touch(p);
    return add.length;
  },
  remove(id: string, itemIds: number[]) {
    const p = get(id);
    const drop = new Set(itemIds);
    p.items = p.items.filter((i) => !drop.has(i.item_id));
    touch(p);
  },
  moveItem(id: string, itemId: number, prev: number | null, next: number | null) {
    const p = get(id);
    const item = p.items.find((i) => i.item_id === itemId);
    if (!item) return;
    p.items = p.items.filter((i) => i !== item);
    let at = p.items.length;
    if (next !== null) at = p.items.findIndex((i) => i.item_id === next);
    else if (prev !== null) at = p.items.findIndex((i) => i.item_id === prev) + 1;
    p.items.splice(at < 0 ? p.items.length : at, 0, item);
    touch(p);
  },
  setFolder(id: string, folder: string | null) {
    const p = get(id);
    p.info.folder_id = folder;
    touch(p, "playlists");
  },
  importRemote(remoteId: string, name: string, description: string | null, tracks: Track[]) {
    const existing = data.playlists.find((p) => p.info.remote_ytm_id === remoteId);
    if (existing) {
      existing.items = items(tracks);
      touch(existing);
      return existing.info.id;
    }
    return playlistCreate(name, description, tracks, remoteId).id;
  },
  findRemote(remoteId: string): string | null {
    return data.playlists.find((p) => p.info.remote_ytm_id === remoteId)?.info.id ?? null;
  },
  containing(trackIds: string[]): string[] {
    const want = new Set(trackIds);
    return data.playlists
      .filter((p) => p.items.some((i) => want.has(i.track.video_id)))
      .map((p) => p.info.id);
  },
  merge(ids: string[], name: string): string {
    const seen = new Set<string>();
    const tracks: Track[] = [];
    for (const id of ids) {
      for (const i of get(id).items) {
        if (seen.has(i.track.video_id)) continue;
        seen.add(i.track.video_id);
        tracks.push(i.track);
      }
    }
    return playlistCreate(name, null, tracks).id;
  },
};

export const folders = {
  list: () => data.folders,
  create(name: string, parent: string | null): string {
    const id = crypto.randomUUID();
    data.folders.push({ id, name, parent_id: parent });
    save("folders");
    changed("playlists");
    return id;
  },
  rename(id: string, name: string) {
    const f = data.folders.find((x) => x.id === id);
    if (f) f.name = name;
    save("folders");
    changed("playlists");
  },
  delete(id: string) {
    data.folders = data.folders.filter((f) => f.id !== id);
    for (const p of data.playlists) if (p.info.folder_id === id) p.info.folder_id = null;
    save("folders", "playlists");
    changed("playlists");
  },
};

// --- Albums and artists --------------------------------------------------------

export const albums = {
  list: () => data.albums,
  isSaved: (id: string) => data.albums.some((a) => a.id === id),
  set(album: AlbumSummary, saved: boolean) {
    data.albums = data.albums.filter((a) => a.id !== album.id);
    if (saved) data.albums.unshift(album);
    save("albums");
    changed("albums");
  },
};

export const artists = {
  list: () => data.artists,
  isFollowed: (id: string) => data.artists.some((a) => a.id === id),
  set(artist: ArtistSummary, followed: boolean) {
    data.artists = data.artists.filter((a) => a.id !== artist.id);
    if (followed) data.artists.unshift(artist);
    save("artists");
    changed("artists");
  },
};

// --- History and recents -------------------------------------------------------

export function recordPlay(track: Track): void {
  data.history.unshift({ track, played_at: now() });
  if (data.history.length > 5000) data.history.length = 5000;
  save("history");
}

export function recentPlays(offset: number, limit: number): PlayEntry[] {
  return data.history.slice(offset, offset + limit);
}

export function recordContext(context: PlayContext, track: Track | null): void {
  let c: Omit<RecentContext, "played_at" | "thumb_url"> | null = null;
  if (context.kind === "playlist") c = { kind: "playlist", id: context.id, name: context.name };
  else if (context.kind === "album") c = { kind: "album", id: context.id, name: context.title };
  else if (context.kind === "artist") c = { kind: "artist", id: context.id, name: context.name };
  if (!c) return;
  const entry: RecentContext = {
    ...c,
    thumb_url: track?.thumbnail?.url ?? null,
    played_at: now(),
  };
  data.contexts = [
    entry,
    ...data.contexts.filter((x) => !(x.kind === c.kind && x.id === c.id)),
  ].slice(0, 50);
  save("contexts");
}

export function recentContexts(limit: number): RecentContext[] {
  return data.contexts.slice(0, limit);
}

export function recentPlaylists(limit: number): string[] {
  const local = new Set(data.playlists.map((p) => p.info.id));
  return data.contexts
    .filter((c) => c.kind === "playlist" && local.has(c.id))
    .map((c) => c.id)
    .slice(0, limit);
}

// --- Hidden --------------------------------------------------------------------

export function hidden(): Hidden {
  return { tracks: data.hiddenTracks, artists: data.hiddenArtists, explicit: data.hideExplicit };
}

export function hideTrack(track: Track, hide: boolean): Hidden {
  data.hiddenTracks = data.hiddenTracks.filter((t) => t.id !== track.video_id);
  if (hide) {
    data.hiddenTracks.push({
      id: track.video_id,
      title: track.title,
      artist: track.artists[0]?.name ?? "",
    });
  }
  save("hiddenTracks");
  return hidden();
}

export function hideArtist(name: string, hide: boolean): Hidden {
  data.hiddenArtists = data.hiddenArtists.filter((a) => a !== name);
  if (hide) data.hiddenArtists.push(name);
  save("hiddenArtists");
  return hidden();
}

export function setHideExplicit(on: boolean): Hidden {
  data.hideExplicit = on;
  save("hideExplicit");
  return hidden();
}

// --- Search history ------------------------------------------------------------

export const searches = {
  list(prefix: string, limit: number): string[] {
    const p = norm(prefix);
    return data.searches
      .filter((s) => norm(s.query).startsWith(p))
      .slice(0, limit)
      .map((s) => s.query);
  },
  record(query: string) {
    const q = query.trim();
    if (!q) return;
    data.searches = [
      { query: q, at: now() },
      ...data.searches.filter((s) => norm(s.query) !== norm(q)),
    ].slice(0, 100);
    save("searches");
  },
  remove(query: string) {
    data.searches = data.searches.filter((s) => s.query !== query);
    save("searches");
  },
  clear() {
    data.searches = [];
    save("searches");
  },
};
