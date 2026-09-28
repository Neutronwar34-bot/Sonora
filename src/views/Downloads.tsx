// Downloads: active queue with live progress, finished files, and offline mode.
import { createResource, For, Match, onCleanup, Show, Switch } from "solid-js";
import { Dynamic } from "solid-js/web";
import { Icon } from "../components/Icon";
import { playTracks } from "../hooks/trackActions";
import { t } from "../i18n";
import { type DownloadJob, ipc } from "../ipc";
import { artistNames } from "../lib/format";
import { downloadedIds, jobs, progress, watchJobs } from "../stores/downloads";
import { enrichProgress, enrichTracks } from "../stores/enrich";
import { settings, updateSettings } from "../stores/settings";
import { slot } from "../themes/registry";

function formatBytes(n: number): string {
  if (n < 1024 * 1024) return `${Math.max(1, Math.round(n / 1024))} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

function percent(job: DownloadJob): number | null {
  const live = progress[job.id];
  const done = live?.done ?? job.bytes_done;
  const total = live?.total ?? job.bytes_total;
  if (job.status === "done") return 100;
  return total ? Math.min(100, Math.round((done / total) * 100)) : null;
}

function JobRow(p: { job: DownloadJob }) {
  const j = () => p.job;
  const pct = () => percent(j());
  const statusText = () => {
    switch (j().status) {
      case "running":
        return pct() != null ? `${pct()} %` : t("downloads.status.running");
      case "queued":
        return t("downloads.status.queued");
      case "paused":
        return t("downloads.status.paused");
      case "failed":
        return t("downloads.status.failed");
      default:
        return j().bytes_total ? formatBytes(j().bytes_total ?? 0) : t("downloads.status.done");
    }
  };
  return (
    <li data-ui="download-row" data-status={j().status}>
      <Dynamic
        component={slot("CoverArt")}
        url={j().track.thumbnail?.url ?? null}
        size={40}
        alt=""
      />
      <div data-ui="download-meta">
        <span data-ui="track-title">{j().track.title}</span>
        <span data-ui="track-artists">{artistNames(j().track)}</span>
        <Show when={j().status === "running" || j().status === "paused"}>
          <progress
            data-ui="download-progress"
            max={100}
            value={pct() ?? undefined}
            aria-label={t("downloads.progress", { title: j().track.title })}
          />
        </Show>
        <Show when={j().status === "failed" && j().error}>
          <span data-ui="download-error">{j().error}</span>
        </Show>
      </div>
      <span data-ui="download-status">{statusText()}</span>
      <div data-ui="download-actions">
        <Switch>
          <Match when={j().status === "running" || j().status === "queued"}>
            <button
              type="button"
              data-ui="icon-button"
              aria-label={t("downloads.pause")}
              title={t("downloads.pause")}
              onClick={() => void ipc.dlPause([j().id])}
            >
              <Icon name="pause" size={18} />
            </button>
          </Match>
          <Match when={j().status === "paused" || j().status === "failed"}>
            <button
              type="button"
              data-ui="icon-button"
              aria-label={t(j().status === "failed" ? "downloads.retry" : "downloads.resume")}
              title={t(j().status === "failed" ? "downloads.retry" : "downloads.resume")}
              onClick={() => void ipc.dlResume([j().id])}
            >
              <Icon name={j().status === "failed" ? "repeat" : "play"} size={18} />
            </button>
          </Match>
          <Match when={j().status === "done"}>
            <button
              type="button"
              data-ui="icon-button"
              aria-label={t("player.play")}
              title={t("player.play")}
              onClick={() => void playTracks({ kind: "tracks" }, [j().track], 0)}
            >
              <Icon name="play" size={18} />
            </button>
          </Match>
        </Switch>
        <button
          type="button"
          data-ui="icon-button"
          aria-label={t(j().status === "done" ? "downloads.deleteFile" : "downloads.cancel")}
          title={t(j().status === "done" ? "downloads.deleteFile" : "downloads.cancel")}
          onClick={() =>
            void (j().status === "done" ? ipc.dlRemove(j().track.video_id) : ipc.dlCancel([j().id]))
          }
        >
          <Icon name="close" size={18} />
        </button>
      </div>
    </li>
  );
}

export default function DownloadsView() {
  onCleanup(watchJobs());
  const [folder] = createResource(() => ipc.dlFolder().catch(() => null));
  const active = () => jobs.list.filter((j) => j.status !== "done");
  const done = () => jobs.list.filter((j) => j.status === "done");
  const offline = () => settings.value?.storage.offline_mode ?? false;

  return (
    <section data-ui="view" data-view="downloads">
      <Dynamic component={slot("PageTitle")} text={t("nav.downloads")} />
      <p data-ui="page-subtitle">
        <Show when={folder()}>{(f) => t("downloads.folder", { folder: f() })}</Show>
      </p>

      <Show when={enrichProgress()?.running ? enrichProgress() : null}>
        {(p) => (
          <p data-ui="setting-hint" role="status">
            {t("enrich.progress", { done: p().done, total: p().total, found: p().found })}
          </p>
        )}
      </Show>
      <div data-ui="toolbar">
        <Dynamic component={slot("Button")} onClick={() => void ipc.dlResume()}>
          {t("downloads.resumeAll")}
        </Dynamic>
        <Dynamic component={slot("Button")} onClick={() => void ipc.dlPause()}>
          {t("downloads.pauseAll")}
        </Dynamic>
        <Dynamic
          component={slot("Button")}
          disabled={enrichProgress()?.running ?? false}
          onClick={() => void enrichTracks([...downloadedIds()])}
        >
          {t("enrich.all")}
        </Dynamic>
        <Dynamic
          component={slot("Button")}
          variant="ghost"
          onClick={() => void ipc.dlClearFinished()}
        >
          {t("downloads.clearFinished")}
        </Dynamic>
        <label data-ui="check">
          <input
            type="checkbox"
            checked={offline()}
            onChange={(e) => {
              const storage = settings.value?.storage;
              if (storage) {
                void updateSettings({
                  storage: { ...storage, offline_mode: e.currentTarget.checked },
                });
              }
            }}
          />
          {t("downloads.offlineMode")}
        </label>
      </div>
      <Show when={offline()}>
        <p data-ui="notice">{t("downloads.offlineNotice")}</p>
      </Show>

      <Show
        when={jobs.list.length > 0}
        fallback={
          <Dynamic
            component={slot("EmptyState")}
            title={t("downloads.emptyTitle")}
            message={t("downloads.emptyMessage")}
          />
        }
      >
        <Show when={active().length > 0}>
          <h2 data-ui="section-title">{t("downloads.active", { count: active().length })}</h2>
          <ul data-ui="download-list">
            <For each={active()}>{(j) => <JobRow job={j} />}</For>
          </ul>
        </Show>
        <Show when={done().length > 0}>
          <h2 data-ui="section-title">{t("downloads.done", { count: done().length })}</h2>
          <ul data-ui="download-list">
            <For each={done()}>{(j) => <JobRow job={j} />}</For>
          </ul>
        </Show>
      </Show>
    </section>
  );
}
