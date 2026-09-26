#!/usr/bin/env node
// Records real YouTube Music Innertube responses into tests/fixtures/ytm/.
//   node scripts/record-fixtures.mjs            record everything
//   node scripts/record-fixtures.mjs search     only names containing "search"
// Tracking fields are stripped to keep fixtures small; the structure is untouched.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const outDir = join(root, "tests", "fixtures", "ytm");
const clients = JSON.parse(readFileSync(join(root, "resources", "innertube-clients.json"), "utf8"));
const music = clients.music;
const only = process.argv[2];

// Search filter params, mirrored from crates/ytm/src/search.rs.
const PARAMS = {
  songs: "EgWKAQIIAWoMEA4QChADEAQQCRAF",
  videos: "EgWKAQIQAWoMEA4QChADEAQQCRAF",
  albums: "EgWKAQIYAWoMEA4QChADEAQQCRAF",
  artists: "EgWKAQIgAWoMEA4QChADEAQQCRAF",
  community_playlists: "EgeKAQQoAEABagwQDhAKEAMQBBAJEAU%3D",
  featured_playlists: "EgeKAQQoADgBagwQDhAKEAMQBBAJEAU%3D",
};

const DROP = new Set([
  "trackingParams",
  "clickTrackingParams",
  "loggingContext",
  "serviceTrackingParams",
]);
// Stream URLs embed the requester's public IP: never commit it.
const scrubIp = (text) => text.replace(/([?&/]ip[=/])[0-9a-fA-F.:%]+/g, "$10.0.0.0");
const strip = (v) => {
  if (typeof v === "string") return scrubIp(v);
  if (Array.isArray(v)) return v.map(strip);
  if (v && typeof v === "object") {
    return Object.fromEntries(
      Object.entries(v)
        .filter(([k]) => !DROP.has(k))
        .map(([k, x]) => [k, strip(x)]),
    );
  }
  return v;
};

// Continuation tokens only work with the visitor id that received them.
async function post(endpoint, body, query = "", visitor = null) {
  const url = `https://music.youtube.com/youtubei/v1/${endpoint}?prettyPrint=false${query}`;
  const res = await fetch(url, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Origin: "https://music.youtube.com",
      Referer: "https://music.youtube.com/",
      "User-Agent": music.userAgent,
      ...(visitor ? { "X-Goog-Visitor-Id": visitor } : {}),
    },
    body: JSON.stringify({
      context: {
        client: {
          clientName: music.clientName,
          clientVersion: music.clientVersion,
          hl: "es",
          gl: "ES",
        },
      },
      ...body,
    }),
  });
  if (!res.ok) throw new Error(`${endpoint}: HTTP ${res.status}`);
  return res.json();
}

const player = clients.player.find((c) => c.name === "visionos");
async function visitorId() {
  const res = await fetch(`https://${player.host}/youtubei/v1/visitor_id?prettyPrint=false`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "User-Agent": player.userAgent },
    body: JSON.stringify({
      context: { client: { clientName: player.clientName, clientVersion: player.clientVersion } },
    }),
  });
  return (await res.json()).responseContext.visitorData;
}

async function postPlayer(videoId, { visitor, client = player } = {}) {
  const res = await fetch(`https://${client.host}/youtubei/v1/player?prettyPrint=false`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "User-Agent": client.userAgent,
      "X-YouTube-Client-Name": String(client.clientNameId),
      "X-YouTube-Client-Version": client.clientVersion,
      ...(visitor ? { "X-Goog-Visitor-Id": visitor } : {}),
    },
    body: JSON.stringify({
      context: {
        client: {
          ...client.context,
          clientName: client.clientName,
          clientVersion: client.clientVersion,
          hl: "es",
          gl: "ES",
          ...(visitor ? { visitorData: visitor } : {}),
        },
      },
      videoId,
      contentCheckOk: true,
      racyCheckOk: true,
      playbackContext: { contentPlaybackContext: { html5Preference: "HTML5_PREF_WANTS" } },
    }),
  });
  if (!res.ok) throw new Error(`player: HTTP ${res.status}`);
  return res.json();
}

const WEB_CLIENT = {
  host: "www.youtube.com",
  clientName: "WEB",
  clientVersion: "2.20260707.00.00",
  clientNameId: 1,
  userAgent: music.userAgent,
  context: {},
};

function save(name, json) {
  mkdirSync(outDir, { recursive: true });
  const file = join(outDir, `${name}.json`);
  writeFileSync(file, `${JSON.stringify(strip(json), null, 1)}\n`);
  console.log(`✓ ${name}.json`);
}

const findShelfContinuation = (json) => {
  const tabs = json?.contents?.tabbedSearchResultsRenderer?.tabs ?? [];
  const sections = tabs[0]?.tabRenderer?.content?.sectionListRenderer?.contents ?? [];
  for (const s of sections) {
    const token = s.musicShelfRenderer?.continuations?.[0]?.nextContinuationData?.continuation;
    if (token) return token;
  }
  return null;
};

// Depth-first search for every value stored under `key`.
const findAll = (v, key, out = []) => {
  if (Array.isArray(v)) for (const x of v) findAll(x, key, out);
  else if (v && typeof v === "object") {
    for (const [k, x] of Object.entries(v)) {
      if (k === key) out.push(x);
      findAll(x, key, out);
    }
  }
  return out;
};
const pageTypeOf = (browse) =>
  browse?.browseEndpointContextSupportedConfigs?.browseEndpointContextMusicConfig?.pageType;

async function artistId() {
  const json = await post("search", { query: "bad bunny", params: PARAMS.artists });
  const b = findAll(json, "browseEndpoint").find((x) => pageTypeOf(x) === "MUSIC_PAGE_TYPE_ARTIST");
  if (!b) throw new Error("no artist in search");
  return b.browseId;
}
const browseArtist = async () => post("browse", { browseId: await artistId() });
async function albumId() {
  const artist = await browseArtist();
  const b = findAll(artist, "browseEndpoint").find(
    (x) => pageTypeOf(x) === "MUSIC_PAGE_TYPE_ALBUM",
  );
  if (!b) throw new Error("no album on artist page");
  return b.browseId;
}
const LONG_PLAYLIST = "RDCLAK5uy_mfut9V_o1n9nVG_m5yZ3ztCif29AHUffI";
const playlistToken = (json) =>
  findAll(findAll(json, "musicPlaylistShelfRenderer")[0], "continuationCommand")[0]?.token ??
  findAll(json, "continuationCommand")[0]?.token ??
  findAll(json, "nextContinuationData")[0]?.continuation;

const jobs = {
  search_all: () => post("search", { query: "bad bunny" }),
  search_songs: () => post("search", { query: "bad bunny", params: PARAMS.songs }),
  search_videos: () => post("search", { query: "bad bunny", params: PARAMS.videos }),
  search_albums: () => post("search", { query: "radiohead", params: PARAMS.albums }),
  search_artists: () => post("search", { query: "rosalia", params: PARAMS.artists }),
  search_community_playlists: () =>
    post("search", { query: "lofi", params: PARAMS.community_playlists }),
  search_featured_playlists: () =>
    post("search", { query: "rock clasico", params: PARAMS.featured_playlists }),
  search_songs_continuation: async () => {
    const first = await post("search", { query: "bad bunny", params: PARAMS.songs });
    const token = findShelfContinuation(first);
    if (!token) throw new Error("no continuation token in songs search");
    const q = `&ctoken=${token}&continuation=${token}&type=next`;
    return post("search", { query: "bad bunny", params: PARAMS.songs }, q);
  },
  search_empty: () => post("search", { query: "zxqvbnmlkjhgf qwpoiuytr", params: PARAMS.songs }),
  suggestions: () => post("music/get_search_suggestions", { input: "bad bu" }),
  artist: browseArtist,
  artist_albums: async () => {
    const artist = await browseArtist();
    // The "Albums" shelf title links to the full discography (browseId + params).
    const b =
      findAll(artist, "browseEndpoint").find(
        (x) => x.params && pageTypeOf(x) === "MUSIC_PAGE_TYPE_ARTIST_DISCOGRAPHY",
      ) ??
      findAll(artist, "browseEndpoint").find((x) => x.params && x.browseId?.startsWith("MPAD"));
    if (!b) throw new Error("no discography link on artist page");
    return post("browse", { browseId: b.browseId, params: b.params });
  },
  album: async () => post("browse", { browseId: await albumId() }),
  playlist: () => post("browse", { browseId: `VL${LONG_PLAYLIST}` }),
  playlist_continuation: async () => {
    const first = await post("browse", { browseId: `VL${LONG_PLAYLIST}` });
    const token = playlistToken(first);
    if (!token) throw new Error("no continuation token in playlist");
    return post("browse", { continuation: token }, "", first.responseContext.visitorData);
  },
  watch_radio: () =>
    post("next", {
      videoId: "0rSFRaxzdkI",
      playlistId: "RDAMVM0rSFRaxzdkI",
      isAudioOnly: true,
      enablePersistentPlaylistPanel: true,
      tunerSettingValue: "AUTOMIX_SETTING_NORMAL",
    }),
  explore_charts: () => post("browse", { browseId: "FEmusic_charts" }),
  explore_moods: () => post("browse", { browseId: "FEmusic_moods_and_genres" }),
  explore_new_releases: () => post("browse", { browseId: "FEmusic_new_releases" }),
  explore_mood_playlists: async () => {
    const moods = await post("browse", { browseId: "FEmusic_moods_and_genres" });
    const b = findAll(moods, "browseEndpoint").find((x) => x.params);
    if (!b) throw new Error("no mood category");
    return post("browse", { browseId: b.browseId, params: b.params });
  },
  home: () => post("browse", { browseId: "FEmusic_home" }),
  home_continuation: async () => {
    const first = await post("browse", { browseId: "FEmusic_home" });
    const token = findAll(first, "nextContinuationData")[0]?.continuation;
    if (!token) throw new Error("no continuation on home");
    const q = `&ctoken=${token}&continuation=${token}&type=next`;
    return post("browse", {}, q, first.responseContext.visitorData);
  },
  lyrics: async () => {
    const next = await post("next", { videoId: "0rSFRaxzdkI", isAudioOnly: true });
    const b = findAll(next, "browseEndpoint").find(
      (x) => pageTypeOf(x) === "MUSIC_PAGE_TYPE_TRACK_LYRICS",
    );
    if (!b) throw new Error("no lyrics tab");
    return post("browse", { browseId: b.browseId });
  },
  player_ok: async () => postPlayer("0rSFRaxzdkI", { visitor: await visitorId() }),
  player_login_required: () => postPlayer("0rSFRaxzdkI"),
  player_unavailable: async () => postPlayer("xxxxxxxxxxx", { visitor: await visitorId() }),
  player_unplayable_web: async () =>
    postPlayer("dQw4w9WgXcQ", { visitor: await visitorId(), client: WEB_CLIENT }),
};

for (const [name, job] of Object.entries(jobs)) {
  if (only && !name.includes(only)) continue;
  try {
    save(name, await job());
  } catch (e) {
    console.error(`✗ ${name}: ${e.message}`);
    process.exitCode = 1;
  }
}
