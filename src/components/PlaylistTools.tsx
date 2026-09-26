// Playlist tools opened from the playlist menu: find duplicates (remove the
// exact ones at once, review the probable ones one by one) and merge several
// playlists into a new one (docs/specs/playlists-export.md).
import { useNavigate } from "@solidjs/router";
import { createResource, createSignal, For, Match, Show, Switch } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { ipc, type PlaylistInfo } from "../ipc";
import { artistNames, formatDuration } from "../lib/format";
import { library } from "../stores/library";
import { closePlaylistTool, playlistTool, showToast } from "../stores/ui";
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

/** Mounted once in the app; shows the tool asked for, if any. */
export default function PlaylistTools() {
  return (
    <Show when={playlistTool()} keyed>
      {(tool) => (
        <Dynamic
          component={slot("Dialog")}
          open
          title={t(tool.kind === "duplicates" ? "dupes.title" : "merge.title")}
          onClose={closePlaylistTool}
        >
          <Show
            when={tool.kind === "duplicates"}
            fallback={<Merge playlist={tool.playlist} onDone={closePlaylistTool} />}
          >
            <Duplicates playlist={tool.playlist} />
          </Show>
        </Dynamic>
      )}
    </Show>
  );
}
