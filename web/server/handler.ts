// Sonora web's server side: the only part that can't run in the browser,
// because YouTube answers neither Innertube nor the audio to other origins.
// It stays dumb on purpose: it adds the client context and forwards. The
// parsing runs in the browser, in the same Rust parsers as the desktop app
// (crates/ytm-wasm).
//
//   POST /api/yt/<endpoint>?hl=&gl=&ctoken=&continuation=&type=
//        body: the Innertube request without `context` → raw Innertube JSON
//   GET  /api/stream/<videoId>   (Range) → the song's audio
//   GET  /api/health
//
// Written against the Fetch API only: Cloudflare Workers (worker.ts), Vercel
// Edge (api/) and Node (scripts/web-serve.mjs, the Vite dev server) share it.

import clients from "../../resources/innertube-clients.json";

type PlayerClient = (typeof clients.player)[number];

const MUSIC = clients.music;
/** Endpoints the browser may reach: catalog reads, never account writes. */
const ENDPOINTS = new Set(["search", "browse", "next", "music/get_search_suggestions"]);
const LOCALE = /^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})?$/;
const VIDEO_ID = /^[\w-]{11}$/;
/** Audio formats a browser plays, best first: AAC 128k, Opus 160k, AAC 256k. */
const ITAGS = [140, 251, 141];

export async function handle(req: Request): Promise<Response | null> {
  const url = new URL(req.url);
  if (!url.pathname.startsWith("/api/")) return null;
  const path = url.pathname.slice("/api/".length);
  try {
    if (path.startsWith("yt/")) return await innertube(req, path.slice(3), url);
    if (path.startsWith("stream/")) return await stream(req, path.slice(7));
    if (path === "health") return json({ ok: true, client: MUSIC.clientVersion });
    return json({ error: "not found" }, 404);
  } catch (e) {
    return json({ error: e instanceof Error ? e.message : String(e) }, 502);
  }
}

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store" },
  });
}

function locale(url: URL): { hl: string; gl: string } {
  const hl = url.searchParams.get("hl") ?? "";
  const gl = url.searchParams.get("gl") ?? "";
  return { hl: LOCALE.test(hl) ? hl : "es", gl: LOCALE.test(gl) ? gl.toUpperCase() : "ES" };
}

async function innertube(req: Request, endpoint: string, url: URL): Promise<Response> {
  if (req.method !== "POST") return json({ error: "POST only" }, 405);
  if (!ENDPOINTS.has(endpoint)) return json({ error: "endpoint not allowed" }, 403);
  const body = (await req.json().catch(() => null)) as Record<string, unknown> | null;
  if (!body || typeof body !== "object" || Array.isArray(body)) {
    return json({ error: "body must be a JSON object" }, 400);
  }
  const { hl, gl } = locale(url);
  const visitor = req.headers.get("x-goog-visitor-id");
  body.context = {
    client: { clientName: MUSIC.clientName, clientVersion: MUSIC.clientVersion, hl, gl },
    user: {},
  };
  let query = "?prettyPrint=false";
  for (const key of ["ctoken", "continuation", "type"]) {
    const v = url.searchParams.get(key);
    if (v) query += `&${key}=${encodeURIComponent(v)}`;
  }
  const headers: Record<string, string> = {
    "content-type": "application/json",
    origin: "https://music.youtube.com",
    referer: "https://music.youtube.com/",
    "user-agent": MUSIC.userAgent,
    "x-youtube-client-name": "67",
    "x-youtube-client-version": MUSIC.clientVersion,
  };
  if (visitor && /^[\w%=-]{8,200}$/.test(visitor)) headers["x-goog-visitor-id"] = visitor;
  let res: Response | null = null;
  // Two quick retries on 5xx and 429, like the desktop client.
  for (let attempt = 0; attempt < 3; attempt++) {
    res = await fetch(`${MUSIC.apiBase}${endpoint}${query}`, {
      method: "POST",
      headers,
      body: JSON.stringify(body),
    });
    if (res.status < 500 && res.status !== 429) break;
    await new Promise((r) => setTimeout(r, 300 * 2 ** attempt));
  }
  if (!res) return json({ error: "no answer" }, 502);
  return new Response(res.body, {
    status: res.status,
    headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store" },
  });
}

interface Resolved {
  url: string;
  mime: string;
  userAgent: string;
  expires: number;
}

/** Resolved stream URLs per video, while this instance lives. */
const resolved = new Map<string, Resolved>();

function clientContext(client: PlayerClient, visitor: string | null) {
  return {
    client: {
      ...client.context,
      clientName: client.clientName,
      clientVersion: client.clientVersion,
      hl: "es",
      gl: "ES",
      ...(visitor ? { visitorData: visitor } : {}),
    },
  };
}

/** Visitor id per player host, like the desktop resolver: bot checks are
 *  milder with one, and a refused one is dropped. */
const visitors = new Map<string, string>();

async function visitorFor(client: PlayerClient): Promise<string | null> {
  const known = visitors.get(client.host);
  if (known) return known;
  try {
    const res = await fetch(`https://${client.host}/youtubei/v1/visitor_id?prettyPrint=false`, {
      method: "POST",
      headers: { "content-type": "application/json", "user-agent": client.userAgent },
      body: JSON.stringify({ context: clientContext(client, null) }),
    });
    const data = (await res.json()) as { responseContext?: { visitorData?: string } };
    const v = data.responseContext?.visitorData ?? null;
    if (v) visitors.set(client.host, v);
    return v;
  } catch {
    return null;
  }
}

function playerBody(client: PlayerClient, videoId: string, visitor: string | null) {
  return {
    context: clientContext(client, visitor),
    videoId,
    contentCheckOk: true,
    racyCheckOk: true,
    playbackContext: { contentPlaybackContext: { html5Preference: "HTML5_PREF_WANTS" } },
  };
}

interface Format {
  itag?: number;
  url?: string;
  mimeType?: string;
  isDrc?: boolean;
  xtags?: string;
}

/** The browser-playable format, skipping "DRC" copies (see resolver/innertube.rs). */
export function pickFormat(formats: Format[]): Format | null {
  for (const itag of ITAGS) {
    const same = formats.filter((f) => f.itag === itag && f.url);
    const normal = same.find(
      (f) => !f.isDrc && !f.xtags?.includes("drc") && !/drc(%3D|=)1/.test(f.url ?? ""),
    );
    if (normal ?? same[0]) return normal ?? same[0] ?? null;
  }
  return null;
}

async function resolve(videoId: string, skip: Set<string>): Promise<Resolved> {
  const errors: string[] = [];
  for (const client of clients.player) {
    if (skip.has(client.name)) continue;
    try {
      const visitor = await visitorFor(client);
      const headers: Record<string, string> = {
        "content-type": "application/json",
        "user-agent": client.userAgent,
        "x-youtube-client-name": String(client.clientNameId),
        "x-youtube-client-version": client.clientVersion,
        origin: `https://${client.host}`,
      };
      if (visitor) headers["x-goog-visitor-id"] = visitor;
      const res = await fetch(`https://${client.host}/youtubei/v1/player?prettyPrint=false`, {
        method: "POST",
        headers,
        body: JSON.stringify(playerBody(client, videoId, visitor)),
      });
      if (!res.ok) {
        errors.push(`${client.name}: HTTP ${res.status}`);
        continue;
      }
      const data = (await res.json()) as {
        playabilityStatus?: { status?: string; reason?: string };
        streamingData?: { adaptiveFormats?: Format[]; expiresInSeconds?: string };
      };
      const status = data.playabilityStatus?.status;
      if (status !== "OK") {
        // A bot check may be tied to a stale visitor id.
        if (status === "LOGIN_REQUIRED") visitors.delete(client.host);
        errors.push(`${client.name}: ${status} ${data.playabilityStatus?.reason ?? ""}`);
        continue;
      }
      const format = pickFormat(data.streamingData?.adaptiveFormats ?? []);
      if (!format?.url) {
        errors.push(`${client.name}: no playable audio`);
        continue;
      }
      const expire = Number(new URL(format.url).searchParams.get("expire"));
      const r: Resolved = {
        url: format.url,
        mime: (format.mimeType ?? "audio/mp4").split(";")[0] ?? "audio/mp4",
        userAgent: client.userAgent,
        expires: Number.isFinite(expire) && expire > 0 ? expire * 1000 : Date.now() + 3 * 3600_000,
      };
      resolved.set(videoId, r);
      if (resolved.size > 300) resolved.delete(resolved.keys().next().value ?? "");
      skip.add(client.name);
      return r;
    } catch (e) {
      errors.push(`${client.name}: ${e instanceof Error ? e.message : String(e)}`);
    }
  }
  throw new Error(`no stream (${errors.join("; ")})`);
}

async function stream(req: Request, videoId: string): Promise<Response> {
  if (!VIDEO_ID.test(videoId)) return json({ error: "bad video id" }, 400);
  const range = req.headers.get("range");
  const wanted = range && /^bytes=\d*-\d*$/.test(range) ? range : "bytes=0-";
  const tried = new Set<string>();
  let cached = resolved.get(videoId);
  if (cached && cached.expires - 60_000 < Date.now()) cached = undefined;
  // The URL may be bound to the IP that resolved it: on a 403 resolve again
  // here (same instance) and with another client.
  for (let attempt = 0; attempt < 3; attempt++) {
    const r = cached ?? (await resolve(videoId, tried));
    cached = undefined;
    const res = await fetch(r.url, {
      headers: { range: wanted, "user-agent": r.userAgent },
      method: req.method === "HEAD" ? "HEAD" : "GET",
    });
    if (res.status === 403 || res.status === 410) {
      resolved.delete(videoId);
      continue;
    }
    const headers = new Headers({
      "content-type": r.mime,
      "accept-ranges": "bytes",
      "cache-control": "private, max-age=3600",
    });
    for (const h of ["content-length", "content-range"]) {
      const v = res.headers.get(h);
      if (v) headers.set(h, v);
    }
    return new Response(res.body, { status: res.status, headers });
  }
  return json({ error: "YouTube refused the audio" }, 502);
}
