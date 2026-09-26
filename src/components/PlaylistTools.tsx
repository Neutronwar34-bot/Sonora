// Playlist tools opened from the playlist menu: find duplicates (remove the
// exact ones at once, review the probable ones one by one) and merge several
// playlists into a new one (docs/specs/playlists-export.md).
import { useNavigate } from "@solidjs/router";
import { createResource, createSignal, For, Match, Show, Switch } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { type ImportReport, ipc, type PlaylistInfo } from "../ipc";
import { artistNames, formatDuration } from "../lib/format";
import { library } from "../stores/library";
import { closePlaylistTool, openPlaylistTool, playlistTool, showToast } from "../stores/ui";
import { slot } from "../themes/registry";

function Duplicates(p: { playlist: PlaylistInfo }) {
  const [report, { refetch }] = createResource(() =>
    ipc.libPlaylistDuplicates(p.playlist.id).catch(() => null),
  );
  const [busy, setBusy] = createSignal(false);
  const remove = async (ids: number[]) => {
    setBusy(true);
    try {
      await ipc.libPlaylistRemove(p.playlist.id, ids);
      await refetch();
    } catch {
      showToast(t("errors.saveFailed"), "error");
    } finally {
      setBusy(false);
    }
  };
  const extra = () => (report()?.exact ?? []).flatMap((d) => d.extra_item_ids);
  return (
    <Switch>
      <Match when={report.loading && !report()}>
        <Dynamic component={slot("Loading")} label={t("common.loading")} />
      </Match>
      <Match when={!report()}>
        <p>{t("errors.loadFailed")}</p>
      </Match>
      <Match when={report()}>
        {(r) => (
          <div data-ui="dupes">
            <Show
              when={r().exact.length > 0 || r().probable.length > 0}
              fallback={<p data-ui="setting-hint">{t("dupes.none")}</p>}
            >
              <Show when={r().exact.length > 0}>
                <section>
                  <h3 data-ui="panel-subtitle">
                    {t("dupes.exact", { songs: r().exact.length, copies: extra().length })}
                  </h3>
                  <ul data-ui="dupes-list">
                    <For each={r().exact}>
                      {(d) => (
                        <li>
                          <span data-ui="track-title">{d.track.title}</span>
                          <span data-ui="track-artists">{artistNames(d.track)}</span>
                          <span data-ui="dupes-count">×{d.extra_item_ids.length + 1}</span>
                        </li>
                      )}
                    </For>
                  </ul>
                  <Dynamic
                    component={slot("Button")}
                    variant="primary"
                    disabled={busy()}
                    onClick={() => void remove(extra())}
                  >
                    {t("dupes.removeExact", { count: extra().length })}
                  </Dynamic>
                </section>
              </Show>
              <Show when={r().probable.length > 0}>
                <section>
                  <h3 data-ui="panel-subtitle">{t("dupes.probable")}</h3>
                  <For each={r().probable}>
                    {(group) => (
                      <ul data-ui="dupes-list" data-group>
                        <For each={group}>
                          {(item) => (
                            <li>
                              <span data-ui="track-title">{item.track.title}</span>
                              <span data-ui="track-artists">
                                {artistNames(item.track)} ·{" "}
                                {formatDuration(item.track.duration_ms ?? 0)}
                              </span>
                              <Dynamic
                                component={slot("Button")}
                                variant="ghost"
                                disabled={busy()}
                                onClick={() => void remove([item.item_id])}
                              >
                                {t("dupes.remove")}
                              </Dynamic>
                            </li>
                          )}
                        </For>
                      </ul>
                    )}
                  </For>
                </section>
              </Show>
            </Show>
          </div>
        )}
      </Match>
    </Switch>
  );
}

function Merge(p: { playlist: PlaylistInfo; onDone: () => void }) {
  const navigate = useNavigate();
  const others = () => library.playlists.filter((x) => x.id !== p.playlist.id && !x.system);
  const [picked, setPicked] = createSignal<string[]>([]);
  const [name, setName] = createSignal("");
  const defaultName = () => {
    const names = [p.playlist, ...others().filter((x) => picked().includes(x.id))].map(
      (x) => x.name,
    );
    return names.join(" + ");
  };
  const toggle = (id: string, on: boolean) =>
    setPicked((list) => (on ? [...list, id] : list.filter((x) => x !== id)));
  const merge = async () => {
    try {
      const id = await ipc.libPlaylistMerge(
        [p.playlist.id, ...picked()],
        name().trim() || defaultName(),
      );
      p.onDone();
      navigate(`/playlist/${id}`);
    } catch {
      showToast(t("errors.saveFailed"), "error");
    }
  };
  return (
    <div data-ui="merge">
      <p data-ui="setting-hint">{t("merge.help", { name: p.playlist.name })}</p>
      <Show when={others().length > 0} fallback={<p>{t("merge.noOthers")}</p>}>
        <ul data-ui="merge-list">
          <For each={others()}>
            {(x) => (
              <li>
                <label data-ui="check">
                  <input
                    type="checkbox"
                    checked={picked().includes(x.id)}
                    onChange={(e) => toggle(x.id, e.currentTarget.checked)}
                  />
                  {x.name}
                  <span data-ui="sidebar-count">{x.track_count}</span>
                </label>
              </li>
            )}
          </For>
        </ul>
        <label data-ui="field">
          <span data-ui="field-label">{t("merge.name")}</span>
          <input
            data-ui="input"
            type="text"
            placeholder={defaultName()}
            value={name()}
            onInput={(e) => setName(e.currentTarget.value)}
          />
        </label>
        <div data-ui="dialog-actions">
          <Dynamic
            component={slot("Button")}
            variant="primary"
            disabled={picked().length === 0}
            onClick={() => void merge()}
          >
            {t("merge.create")}
          </Dynamic>
        </div>
      </Show>
    </div>
  );
}

function ImportResult(p: { report: ImportReport; onDone: () => void }) {
  const navigate = useNavigate();
  const [added, setAdded] = createSignal<ReadonlySet<string>>(new Set());
  const add = async (videoId: string) => {
    const item = p.report.review.find((r) => r.candidate.video_id === videoId);
    if (!item) return;
    try {
      await ipc.libPlaylistAdd(p.report.playlist_id, [item.candidate], null);
      setAdded((s) => new Set([...s, videoId]));
    } catch {
      showToast(t("errors.saveFailed"), "error");
    }
  };
  return (
    <div data-ui="dupes">
      <p>
        {t("import.summary", {
          name: p.report.name,
          added: p.report.added,
          local: p.report.local,
          matched: p.report.matched,
        })}
      </p>
      <Show when={p.report.review.length > 0}>
        <section>
          <h3 data-ui="panel-subtitle">{t("import.review")}</h3>
          <ul data-ui="dupes-list">
            <For each={p.report.review}>
              {(r) => (
                <li>
                  <span data-ui="track-title">{r.wanted}</span>
                  <span data-ui="track-artists">
                    → {r.candidate.title} · {artistNames(r.candidate)} (
                    {Math.round((r.score ?? 0) * 100)}
                    %)
                  </span>
                  <Dynamic
                    component={slot("Button")}
                    variant="ghost"
                    disabled={added().has(r.candidate.video_id)}
                    onClick={() => void add(r.candidate.video_id)}
                  >
                    {t(added().has(r.candidate.video_id) ? "import.added" : "import.add")}
                  </Dynamic>
                </li>
              )}
            </For>
          </ul>
        </section>
      </Show>
      <Show when={p.report.unmatched.length > 0}>
        <section>
          <h3 data-ui="panel-subtitle">
            {t("import.unmatched", { count: p.report.unmatched.length })}
          </h3>
          <ul data-ui="dupes-list">
            <For each={p.report.unmatched.slice(0, 200)}>{(w) => <li>{w}</li>}</For>
          </ul>
        </section>
      </Show>
      <div data-ui="dialog-actions">
        <Dynamic
          component={slot("Button")}
          variant="primary"
          onClick={() => {
            p.onDone();
            navigate(`/playlist/${p.report.playlist_id}`);
          }}
        >
          {t("import.open")}
        </Dynamic>
      </div>
    </div>
  );
}

/** Mounted once in the app; shows the tool asked for, if any. */
export default function PlaylistTools() {
  const title = (kind: string) =>
    t(kind === "duplicates" ? "dupes.title" : kind === "merge" ? "merge.title" : "import.title");
  return (
    <Show when={playlistTool()} keyed>
      {(tool) => (
        <Dynamic
          component={slot("Dialog")}
          open
          title={title(tool.kind)}
          onClose={closePlaylistTool}
        >
          <Switch>
            <Match when={tool.kind === "import" && tool}>
              {(it) => <ImportResult report={it().report} onDone={closePlaylistTool} />}
            </Match>
            <Match when={tool.kind === "duplicates" && "playlist" in tool && tool}>
              {(d) => <Duplicates playlist={d().playlist} />}
            </Match>
            <Match when={tool.kind === "merge" && "playlist" in tool && tool}>
              {(m) => <Merge playlist={m().playlist} onDone={closePlaylistTool} />}
            </Match>
          </Switch>
        </Dynamic>
      )}
    </Show>
  );
}

/** Imports a playlist file and shows what happened. */
export async function importPlaylistFile() {
  try {
    const report = await ipc.libPlaylistImport();
    if (report) openPlaylistTool({ kind: "import", report });
  } catch {
    showToast(t("import.failed"), "error");
  }
}

export async function exportAllPlaylists(format: import("../ipc").ExportFormat) {
  try {
    const path = await ipc.libExportAll(format);
    if (path) showToast(t("export.done", { path }), "success");
  } catch {
    showToast(t("export.failed"), "error");
  }
}
