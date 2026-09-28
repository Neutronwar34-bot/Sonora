// Metadata enrichment (AcoustID + MusicBrainz): queue tracks and follow the
// progress; a toast sums up the result when the queue finishes.
import { createSignal } from "solid-js";
import { t } from "../i18n";
import { type EnrichChanged, events, ipc, type Track } from "../ipc";
import { settings } from "./settings";
import { showToast } from "./ui";

const [enrichProgress, setEnrichProgress] = createSignal<EnrichChanged | null>(null);

export { enrichProgress };

let started = false;

function finished(p: EnrichChanged) {
  if (p.stopped === "no_key" || p.stopped === "invalid_key") {
    showToast(t(p.stopped === "no_key" ? "enrich.noKey" : "enrich.invalidKey"), "error");
    return;
  }
  showToast(
    t("enrich.finished", { found: p.found, missing: p.not_found + p.failed }),
    p.found > 0 ? "success" : "info",
  );
}

/** Subscribes to enrichment progress. Safe to call twice. */
export async function loadEnrich(): Promise<void> {
  if (started) return;
  started = true;
  await events.enrichChanged.listen((e) => {
    const was = enrichProgress()?.running ?? false;
    setEnrichProgress(e.payload);
    if (was && !e.payload.running) finished(e.payload);
  });
  setEnrichProgress(await ipc.enrichStatus().catch(() => null));
}

/** Tracks whose file can be fingerprinted (downloaded or imported). */
export const canEnrich = (track: Track, downloaded: boolean) =>
  downloaded || track.kind === "local";

export async function enrichTracks(ids: string[]) {
  if (!settings.value?.accounts.acoustid_key?.trim()) {
    showToast(t("enrich.noKey"), "error");
    return;
  }
  if (ids.length === 0) {
    showToast(t("enrich.nothing"), "info");
    return;
  }
  try {
    const n = await ipc.enrichTracks(ids);
    showToast(t("enrich.queued", { count: n }), "success");
  } catch {
    showToast(t("errors.saveFailed"), "error");
  }
}
