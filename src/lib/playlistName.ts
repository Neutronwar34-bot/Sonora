// Display names of playlists: generated ones (mixes, discovery, radar) are
// named in the interface language; the stored name is only a fallback.
import { t } from "../i18n";
import type { PlaylistInfo } from "../ipc";

export function playlistTitle(p: Pick<PlaylistInfo, "name" | "system">): string {
  const kind = p.system;
  if (!kind) return p.name;
  if (kind.startsWith("daily_mix:")) return t("mixes.daily", { n: kind.slice(10) });
  if (kind === "discover_weekly") return t("mixes.discover");
  if (kind === "release_radar") return t("mixes.radar");
  return p.name;
}

/** Subtitle for a generated playlist card. */
export function playlistBlurb(p: Pick<PlaylistInfo, "description" | "system">): string {
  const kind = p.system ?? "";
  if (kind === "discover_weekly") return t("mixes.discoverBlurb");
  if (kind === "release_radar") return t("mixes.radarBlurb");
  return p.description ?? "";
}
