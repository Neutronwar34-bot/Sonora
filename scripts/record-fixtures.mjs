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
const strip = (v) => {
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

async function post(endpoint, body, query = "") {
  const url = `https://music.youtube.com/youtubei/v1/${endpoint}?prettyPrint=false${query}`;
  const res = await fetch(url, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Origin: "https://music.youtube.com",
      Referer: "https://music.youtube.com/",
      "User-Agent": music.userAgent,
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
