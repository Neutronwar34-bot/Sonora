// Download state: which tracks are downloaded (badges), the job list and live
// progress (batched by Rust every 500 ms).
import { createSignal } from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import { t } from "../i18n";
import { type DownloadJob, events, ipc, type NewDownload, type Track } from "../ipc";
import { showStamp } from "./stamp";
import { showToast } from "./ui";

const [downloadedIds, setDownloadedIds] = createSignal<ReadonlySet<string>>(new Set());
const [jobs, setJobs] = createStore<{ list: DownloadJob[] }>({ list: [] });
const [progress, setProgress] = createStore<Record<number, { done: number; total: number | null }>>(
  {},
);

export { downloadedIds, jobs, progress };

export const isDownloaded = (id: string) => downloadedIds().has(id);

let watchingJobs = 0;
let started = false;

async function reloadIds() {
  setDownloadedIds(new Set(await ipc.dlDownloadedIds()));
}

export async function reloadJobs() {
  setJobs("list", reconcile(await ipc.dlList(1000), { key: "id" }));
}

/** Subscribes to download events. Safe to call twice. */
export async function loadDownloads(): Promise<void> {
  if (started) return;
  started = true;
  await events.downloadsChanged.listen((e) => {
    if (e.payload.finished) {
      showStamp(e.payload.finished, "downloaded");
      void reloadIds();
    }
    if (watchingJobs > 0) void reloadJobs();
  });
  await events.downloadsProgress.listen((e) => {
    for (const p of e.payload.items) {
      setProgress(p.id, { done: p.bytes_done, total: p.bytes_total });
    }
  });
  await reloadIds().catch(console.error);
}

/** The Downloads view keeps the job list fresh only while it's open. */
export function watchJobs(): () => void {
  watchingJobs++;
  void reloadJobs().catch(console.error);
  return () => {
    watchingJobs--;
  };
}

/** Queues tracks for download (skipping ones already downloaded or queued). */
export async function download(items: NewDownload[]) {
  try {
    const n = await ipc.dlEnqueue(items);
    showToast(
      n > 0 ? t("downloads.queued", { count: n }) : t("downloads.nothingNew"),
      n > 0 ? "success" : "info",
    );
  } catch (e) {
    showToast(t("errors.saveFailed"), "error");
    console.error(e);
  }
}

export const downloadTracks = (tracks: Track[], collection: string | null = null) =>
  download(tracks.map((track) => ({ track, track_no: null, album_artist: null, collection })));

export async function removeDownloads(tracks: Track[]) {
  for (const x of tracks) await ipc.dlRemove(x.video_id);
  await reloadIds();
  showToast(t("downloads.removed", { count: tracks.length }), "success");
}
