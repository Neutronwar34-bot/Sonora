// Lyrics on the web: LRCLIB (synced when it has them, like the desktop), then
// the YouTube Music lyrics tab (plain text).
import type { LyricLineView, LyricsView, Track } from "../../src/ipc";
import { data, save } from "./store";
import * as ytm from "./ytm";

interface LrcLib {
  syncedLyrics?: string | null;
  plainLyrics?: string | null;
  instrumental?: boolean;
  duration?: number;
}

const LRC_LINE = /^\[(\d+):(\d+(?:\.\d+)?)\](.*)$/;

export function parseLrc(text: string): LyricLineView[] {
  const lines: LyricLineView[] = [];
  for (const raw of text.split(/\r?\n/)) {
    const m = LRC_LINE.exec(raw.trim());
    if (!m) continue;
    lines.push({
      time_ms: Math.round((Number(m[1]) * 60 + Number(m[2])) * 1000),
      text: (m[3] ?? "").trim(),
    });
  }
  return lines;
}

function plain(text: string): LyricLineView[] {
  return text.split(/\r?\n/).map((line) => ({ time_ms: null, text: line }));
}

async function lrclib(track: Track): Promise<LrcLib | null> {
  const artist = track.artists[0]?.name ?? "";
  const params = new URLSearchParams({ track_name: track.title, artist_name: artist });
  if (track.album?.title) params.set("album_name", track.album.title);
  if (track.duration_ms) params.set("duration", String(Math.round(track.duration_ms / 1000)));
  const get = await fetch(`https://lrclib.net/api/get?${params}`).catch(() => null);
  if (get?.ok) {
    const hit = (await get.json()) as LrcLib;
    if (hit.syncedLyrics || hit.instrumental) return hit;
  }
  // Not an exact match (or no times): search, preferring synced and close durations.
  const q = new URLSearchParams({ track_name: track.title, artist_name: artist });
  const res = await fetch(`https://lrclib.net/api/search?${q}`).catch(() => null);
  if (!res?.ok) return null;
  const list = (await res.json()) as LrcLib[];
  const dur = (track.duration_ms ?? 0) / 1000;
  const close = list.filter((l) => !dur || !l.duration || Math.abs(l.duration - dur) <= 4);
  return close.find((l) => l.syncedLyrics) ?? close.find((l) => l.plainLyrics) ?? null;
}

export async function getLyrics(track: Track): Promise<LyricsView | null> {
  const offset = data.lyricsOffsets[track.video_id] ?? 0;
  const hit = await lrclib(track).catch(() => null);
  if (hit?.instrumental) {
    return {
      source: "lrclib",
      synced: false,
      instrumental: true,
      lines: [],
      offset_ms: offset,
      credit: null,
    };
  }
  if (hit?.syncedLyrics) {
    return {
      source: "lrclib",
      synced: true,
      instrumental: false,
      lines: parseLrc(hit.syncedLyrics),
      offset_ms: offset,
      credit: null,
    };
  }
  try {
    const watch = await ytm.watch(
      { video_id: track.video_id, playlist_id: null, params: null },
      false,
      null,
    );
    if (watch.lyrics_id) {
      const yt = await ytm.lyrics(watch.lyrics_id);
      if (yt?.text) {
        return {
          source: "ytm",
          synced: false,
          instrumental: false,
          lines: plain(yt.text),
          offset_ms: offset,
          credit: yt.source,
        };
      }
    }
  } catch {
    // Fall back to LRCLIB's plain text below.
  }
  if (hit?.plainLyrics) {
    return {
      source: "lrclib",
      synced: false,
      instrumental: false,
      lines: plain(hit.plainLyrics),
      offset_ms: offset,
      credit: null,
    };
  }
  return null;
}

export function setOffset(trackId: string, offsetMs: number): void {
  data.lyricsOffsets[trackId] = Math.max(-5000, Math.min(5000, Math.round(offsetMs)));
  save("lyricsOffsets");
}
