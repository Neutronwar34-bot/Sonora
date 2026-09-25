// Small formatting helpers shared by every theme.
import type { Track } from "../ipc";
import type { TrackView } from "../themes/contracts";

/** 225000 → "3:45"; 3723000 → "1:02:03". */
export function formatDuration(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms) || ms < 0) return "–:––";
  const total = Math.floor(ms / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const ss = String(s).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

export function artistNames(track: Pick<Track, "artists">): string {
  return track.artists.map((a) => a.name).join(", ");
}

/** Domain track → the view model theme components render. */
export function toTrackView(t: Track, extra?: Partial<TrackView>): TrackView {
  return {
    id: t.video_id,
    title: t.title,
    artists: t.artists.map((a) => ({ id: a.id, name: a.name })),
    album: t.album ? { id: t.album.id, title: t.album.title } : null,
    durationMs: t.duration_ms,
    thumbUrl: t.thumbnail?.url ?? null,
    explicit: t.explicit,
    liked: false,
    downloaded: false,
    ...extra,
  };
}
