// Sonora web inside another page (RASTER's web version): the same state and
// orders as the desktop bridge (src-tauri/src/raster.rs), over postMessage
// instead of HTTP on 127.0.0.1.
//
//   parent → Sonora: { sonora: "orden", orden: "pausa" | "siguiente" | "anterior" }
//                    { sonora: "orden", orden: "volumen", v: 0..1 }
//                    { sonora: "orden", orden: "buscar", q: "texto" }      (opens the search)
//                    { sonora: "orden", orden: "reproducir", q: "texto" }  (plays the first song)
//                    { sonora: "orden", orden: "lista", q: "texto" }       (asks for the songs found)
//                    { sonora: "orden", orden: "tocar", i: 0 }             (plays song i of that list)
//                    { sonora: "estado?" }                                  (asks for the state)
//   Sonora → parent: { sonora: "listo" } once, then
//                    { sonora: "estado", estado: { title, artists, cover, playing,
//                      positionMs, durationMs, volume, muted, hasNext, hasPrevious } }
//                    on every change and each second while playing;
//                    { sonora: "resultados", q, canciones: [{ title, artists, cover, durationMs }] }
//                    { sonora: "error", orden, error } when an order fails.
//
// The orders only drive playback and search: nothing reads or changes the
// listener's library, so any page may embed it.
import type { PlayerStateView, Track } from "../../src/ipc";
import { listenBus } from "./bus";
import * as player from "./player";
import * as ytm from "./ytm";

function stateJson(s: PlayerStateView) {
  const t = s.current?.track;
  return {
    title: t?.title ?? null,
    artists: t ? t.artists.map((a) => a.name).join(", ") : null,
    cover: t?.thumbnail?.url ?? null,
    playing: s.status === "playing",
    positionMs: s.position_ms,
    durationMs: s.duration_ms,
    volume: s.volume,
    muted: s.muted,
    hasNext: s.has_next,
    hasPrevious: s.has_previous,
  };
}

function post(message: object) {
  window.parent.postMessage(message, "*");
}

function openSearch(q: string) {
  history.pushState(null, "", `/search?q=${encodeURIComponent(q)}`);
  window.dispatchEvent(new PopStateEvent("popstate"));
}

/** Songs a page can show in its own list at once. */
const LIST_MAX = 20;
/** What the last "lista" found: "tocar" plays from here. */
let listed: { q: string; tracks: Track[] } = { q: "", tracks: [] };

async function findSongs(q: string): Promise<Track[]> {
  const page = await ytm.search(q, "songs", null);
  const tracks = page.items.flatMap((i) => (i.type === "track" ? [i.item as Track] : []));
  return tracks.slice(0, LIST_MAX);
}

async function playFirst(q: string) {
  const tracks = await findSongs(q);
  if (tracks.length === 0) throw new Error("sin resultados");
  player.play({ kind: "search", query: q }, tracks, 0);
}

let asked = 0;

async function list(q: string) {
  const mine = ++asked;
  const tracks = await findSongs(q);
  if (mine !== asked) return; // a newer search is on its way
  listed = { q, tracks };
  post({
    sonora: "resultados",
    q,
    canciones: tracks.map((t) => ({
      title: t.title,
      artists: t.artists.map((a) => a.name).join(", "),
      cover: t.thumbnail?.url ?? null,
      durationMs: t.duration_ms,
    })),
  });
}

function playListed(i: unknown) {
  if (typeof i !== "number" || !Number.isInteger(i) || !listed.tracks[i]) throw new Error("i");
  player.play({ kind: "search", query: listed.q }, listed.tracks, i);
}

async function run(order: string, msg: { v?: unknown; q?: unknown; i?: unknown }) {
  const q = typeof msg.q === "string" ? msg.q.trim().slice(0, 200) : "";
  switch (order) {
    case "pausa":
      return player.actions.toggle();
    case "siguiente":
      return player.actions.next();
    case "anterior":
      return player.actions.previous();
    case "volumen": {
      const v = Number(msg.v);
      if (!Number.isFinite(v)) throw new Error("v");
      return player.actions.setVolume(Math.min(1, Math.max(0, v)));
    }
    case "buscar":
      if (!q) throw new Error("q");
      return openSearch(q);
    case "reproducir":
      if (!q) throw new Error("q");
      return playFirst(q);
    case "lista":
      if (!q) throw new Error("q");
      return list(q);
    case "tocar":
      return playListed(msg.i);
    default:
      throw new Error("unknown order");
  }
}

let installed = false;

export function installEmbed(): void {
  if (installed || typeof window === "undefined" || window.parent === window) return;
  installed = true;
  document.documentElement.dataset.embedded = "";
  window.addEventListener("message", (e) => {
    const msg = e.data as { sonora?: unknown; orden?: unknown };
    if (!msg || typeof msg !== "object") return;
    if (msg.sonora === "estado?") post({ sonora: "estado", estado: stateJson(player.stateView()) });
    if (msg.sonora !== "orden" || typeof msg.orden !== "string") return;
    const order = msg.orden;
    Promise.resolve(run(order, msg as { v?: unknown; q?: unknown; i?: unknown })).catch(
      (err: unknown) =>
        post({
          sonora: "error",
          orden: order,
          error: err instanceof Error ? err.message : String(err),
        }),
    );
  });
  listenBus("player-state-changed", (e) =>
    post({ sonora: "estado", estado: stateJson(e.payload as PlayerStateView) }),
  );
  setInterval(() => {
    const s = player.stateView();
    if (s.status === "playing") post({ sonora: "estado", estado: stateJson(s) });
  }, 1000);
  post({ sonora: "listo" });
}
