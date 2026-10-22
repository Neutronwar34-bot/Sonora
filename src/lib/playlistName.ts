// Display names of playlists: generated ones (mixes, discovery, radar) are
// named in the interface language; the stored name is only a fallback.
import { type MessageKey, t } from "../i18n";
import type { PlaylistInfo } from "../ipc";

/** Display name of a canonical genre id (`hiphop`, `rnb`...). */
export function genreName(id: string): string {
  const key = `genre.${id}` as MessageKey;
  const name = t(key);
  return name === key ? id : name;
}

export function playlistTitle(p: Pick<PlaylistInfo, "name" | "system">): string {
  const kind = p.system;
  if (!kind) return p.name;
  if (kind.startsWith("daily_mix:")) return t("mixes.daily", { n: kind.slice(10) });
  if (kind === "discover_weekly") return t("mixes.discover");
  if (kind === "discover_genre") return t("mixes.discoverGenre", { genre: genreName(p.name) });
  if (kind === "release_radar") return t("mixes.radar");
  if (kind.startsWith("genre_mix:")) return t("mixes.genre", { genre: genreName(kind.slice(10)) });
  if (kind.startsWith("decade_mix:")) return t("mixes.decade", { decade: kind.slice(11) });
  if (kind.startsWith("artist_mix:")) return t("mixes.artist", { name: p.name });
  return p.name;
}

/** Subtitle for a generated playlist card. */
export function playlistBlurb(
  p: Pick<PlaylistInfo, "description" | "system"> & Partial<Pick<PlaylistInfo, "name">>,
): string {
  const kind = p.system ?? "";
  if (kind === "discover_weekly") return t("mixes.discoverBlurb");
  // Its description is the genre's id ("electronic"): said in words.
  if (kind === "discover_genre")
    return t("mixes.discoverGenreBlurb", { genre: genreName(p.name ?? p.description ?? "") });
  if (kind === "release_radar") return t("mixes.radarBlurb");
  return p.description ?? "";
}
