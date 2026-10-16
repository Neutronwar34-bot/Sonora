// Local playlist: rows loaded by ranges, drag to reorder (fractional index in
// Rust), drop tracks in, remove, and edit name/description/cover.

import { useNavigate, useSearchParams } from "@solidjs/router";
import {
  createEffect,
  createMemo,
  createSignal,
  For,
  on,
  onCleanup,
  onMount,
  Show,
} from "solid-js";
import { Dynamic } from "solid-js/web";
import PlaylistRecommendations from "../components/PlaylistRecommendations";
import SharePlaylistDialog from "../components/SharePlaylistDialog";
import { playlistMenu } from "../components/SidebarPlaylists";
import TrackList from "../components/TrackList";
import { createRangeList } from "../hooks/rangeList";
import { playFromSlice, playTracks } from "../hooks/trackActions";
import { type MessageKey, t } from "../i18n";
import { ipc, type PlayContext, type PlaylistInfo, type PlaylistItem, type Track } from "../ipc";
import { formatLongDuration } from "../lib/format";
import { fold, matchScore } from "../lib/fuzzy";
import { coverUrl } from "../lib/images";
import { playlistTitle } from "../lib/playlistName";
import { onLibraryChanged } from "../stores/library";
import { openSmartEditor, showToast } from "../stores/ui";
import { slot } from "../themes/registry";
import { LoadingPage } from "./LoadError";

const COVER_PX = 600;

/** "Sort by" of a playlist (like Spotify's): the saved order stays as it is. */
type PlaylistSort = "custom" | "title" | "artist" | "album" | "added" | "duration";
const SORTS: { key: PlaylistSort; label: MessageKey }[] = [
  { key: "custom", label: "playlist.sort.custom" },
  { key: "title", label: "library.sort.title" },
  { key: "artist", label: "library.sort.artist" },
  { key: "album", label: "library.sort.album" },
  { key: "added", label: "library.sort.added" },
  { key: "duration", label: "library.sort.duration" },
];

const byText = (pick: (i: PlaylistItem) => string) => (a: PlaylistItem, b: PlaylistItem) =>
  fold(pick(a)).localeCompare(fold(pick(b)));
const COMPARE: Record<
  Exclude<PlaylistSort, "custom">,
  (a: PlaylistItem, b: PlaylistItem) => number
> = {
  title: byText((i) => i.track.title),
  artist: byText((i) => i.track.artists[0]?.name ?? ""),
  album: byText((i) => i.track.album?.title ?? ""),
  added: (a, b) => b.added_at - a.added_at,
  duration: (a, b) => (a.track.duration_ms ?? 0) - (b.track.duration_ms ?? 0),
};

/** Downscales a picked image to a 600 px square JPEG (small IPC payload). */
async function toCoverBytes(file: File): Promise<number[]> {
  const bitmap = await createImageBitmap(file);
  const side = Math.min(bitmap.width, bitmap.height);
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = Math.min(COVER_PX, side);
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("no 2d context");
  // Center crop to a square.
  ctx.drawImage(
    bitmap,
    (bitmap.width - side) / 2,
    (bitmap.height - side) / 2,
    side,
    side,
    0,
    0,
    canvas.width,
    canvas.height,
  );
  const blob = await new Promise<Blob | null>((r) => canvas.toBlob(r, "image/jpeg", 0.88));
  if (!blob) throw new Error("encode failed");
  return Array.from(new Uint8Array(await blob.arrayBuffer()));
}

function EditDialog(p: { info: PlaylistInfo; open: boolean; onClose: () => void }) {
  const [name, setName] = createSignal(p.info.name);
  const [description, setDescription] = createSignal(p.info.description ?? "");
  const [busy, setBusy] = createSignal(false);
  let file: HTMLInputElement | undefined;

  const save = async () => {
    setBusy(true);
    try {
      await ipc.libPlaylistUpdate(p.info.id, name(), description());
      p.onClose();
    } catch {
      showToast(t("errors.saveFailed"), "error");
    } finally {
      setBusy(false);
    }
  };

  const setCover = async (f: File | undefined) => {
    if (!f) return;
    setBusy(true);
    try {
      await ipc.libPlaylistSetCover(p.info.id, await toCoverBytes(f));
    } catch {
      showToast(t("playlist.coverFailed"), "error");
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dynamic
      component={slot("Dialog")}
      title={t("playlist.edit")}
      open={p.open}
      onClose={p.onClose}
    >
      <form
        data-ui="dialog-form"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        <Dynamic
          component={slot("Input")}
          label={t("playlist.name")}
          value={name()}
          onInput={setName}
        />
        <label data-ui="field">
          <span data-ui="field-label">{t("playlist.description")}</span>
          <textarea
            data-ui="textarea"
            value={description()}
            onInput={(e) => setDescription(e.currentTarget.value)}
          />
        </label>
        <div data-ui="field">
          <span data-ui="field-label">{t("playlist.cover")}</span>
          <div data-ui="dialog-actions" style={{ "justify-content": "flex-start" }}>
            <input
              ref={file}
              type="file"
              accept="image/jpeg,image/png,image/webp"
              hidden
              onChange={(e) => void setCover(e.currentTarget.files?.[0])}
            />
            <Dynamic component={slot("Button")} disabled={busy()} onClick={() => file?.click()}>
              {t("playlist.chooseCover")}
            </Dynamic>
            <Show when={p.info.cover_path}>
              <Dynamic
                component={slot("Button")}
                variant="ghost"
                disabled={busy()}
                onClick={() => void ipc.libPlaylistSetCover(p.info.id, null)}
              >
                {t("playlist.removeCover")}
              </Dynamic>
            </Show>
          </div>
        </div>
        <div data-ui="dialog-actions">
          <Dynamic component={slot("Button")} variant="ghost" onClick={p.onClose}>
            {t("common.cancel")}
          </Dynamic>
          <button type="submit" data-ui="button" data-variant="primary" disabled={busy()}>
            {t("common.save")}
          </button>
        </div>
      </form>
    </Dynamic>
  );
}

export default function LocalPlaylist(p: { id: string }) {
  const navigate = useNavigate();
  const [params, setParams] = useSearchParams<{ edit?: string }>();
  const [info, setInfo] = createSignal<PlaylistInfo | null | undefined>(undefined);
  const [sharing, setSharing] = createSignal(false);
  const list = createRangeList<PlaylistItem>(
    async () => (await ipc.libPlaylistGet(p.id))?.track_count ?? 0,
    (offset, limit) => ipc.libPlaylistItems(p.id, offset, limit),
  );
  const tracks = (): (Track | undefined)[] => list.rows().map((i) => i?.track);
  const title = () => {
    const i = info();
    return i ? playlistTitle(i) : "";
  };
  const context = (): PlayContext => ({ kind: "playlist", id: p.id, name: title() });
  /** Generated playlists (mixes, discovery, radar) can only be copied. */
  const readOnly = () => Boolean(info()?.system);
  const [refreshing, setRefreshing] = createSignal(false);
  const refreshWeekly = async () => {
    setRefreshing(true);
    try {
      const n = await ipc.discoveryRefreshWeekly();
      showToast(t("weekly.refreshed", { count: n }), "success");
    } catch {
      showToast(t("weekly.refreshFailed"), "error");
    } finally {
      setRefreshing(false);
    }
  };
  /** Smart playlists compute their songs: no adding, removing or reordering. */
  const fixedItems = () => readOnly() || Boolean(info()?.smart);
  const saveCopy = async () => {
    try {
      const copy = await ipc.libPlaylistDuplicate(p.id, title());
      showToast(t("playlist.copied"), "success");
      navigate(`/playlist/${copy.id}`);
    } catch {
      showToast(t("errors.saveFailed"), "error");
    }
  };

  const loadInfo = () =>
    ipc
      .libPlaylistGet(p.id)
      .then(setInfo)
      .catch(() => setInfo(null));
  onMount(() => {
    void loadInfo();
    void list.reload();
  });
  onCleanup(
    onLibraryChanged((e) => {
      if (e.playlist_id && e.playlist_id !== p.id) return;
      void loadInfo();
      if (e.scope === "playlist_items" || e.scope === "mixes") void list.reload();
    }),
  );

  const editing = () => params.edit === "1";
  const closeEdit = () => setParams({ edit: undefined });

  const slice = async (from: number, to: number) =>
    (await list.slice(from, to)).map((i) => i.track);
  const play = (index: number, mode: "row" | "ordered" | "shuffle") =>
    void playFromSlice(context(), slice, list.count(), index, mode);

  /** Moves the rows at `from` so they land before row `to`, keeping their order. */
  const reorder = async (from: number[], to: number) => {
    const rows = list.rows();
    const moving = [...from].sort((a, b) => a - b);
    const set = new Set(moving);
    let prevIdx = to - 1;
    while (prevIdx >= 0 && set.has(prevIdx)) prevIdx--;
    let nextIdx = to;
    while (nextIdx < rows.length && set.has(nextIdx)) nextIdx++;
    let prev = prevIdx >= 0 ? (rows[prevIdx]?.item_id ?? null) : null;
    const next = nextIdx < rows.length ? (rows[nextIdx]?.item_id ?? null) : null;
    try {
      for (const i of moving) {
        const item = rows[i];
        if (!item) continue;
        await ipc.libPlaylistMoveItem(p.id, item.item_id, prev, next);
        prev = item.item_id;
      }
    } catch {
      showToast(t("errors.saveFailed"), "error");
    }
  };

  const remove = async (indices: number[]) => {
    const ids = indices.map((i) => list.rows()[i]?.item_id).filter((x) => x != null);
    await ipc.libPlaylistRemove(p.id, ids as number[]);
  };

  // Search in the playlist and "sort by": the whole list is loaded once and
  // shaped here; the saved order (and drag to reorder) is the "custom" one.
  const [query, setQuery] = createSignal("");
  const [sort, setSort] = createSignal<PlaylistSort>("custom");
  const shaping = () => query().trim() !== "" || sort() !== "custom";
  const [all, setAll] = createSignal<PlaylistItem[]>([]);
  const loadAll = async () => {
    const n = Math.max(list.count(), info()?.track_count ?? 0, 1);
    setAll(await ipc.libPlaylistItems(p.id, 0, n));
  };
  createEffect(
    on(shaping, (active) => {
      if (active) void loadAll();
    }),
  );
  onCleanup(
    onLibraryChanged((e) => {
      if (e.playlist_id && e.playlist_id !== p.id) return;
      if (shaping() && e.scope === "playlist_items") void loadAll();
    }),
  );
  const shown = createMemo(() => {
    let items = all();
    const q = query().trim();
    if (q) {
      items = items.filter(
        (i) =>
          matchScore(
            `${i.track.title} ${i.track.artists.map((a) => a.name).join(" ")} ${i.track.album?.title ?? ""}`,
            q,
          ) > 0,
      );
    }
    const key = sort();
    return key === "custom" ? items : [...items].sort(COMPARE[key]);
  });
  const shownTracks = () => shown().map((i) => i.track);
  const removeShown = async (indices: number[]) => {
    const ids = indices.map((i) => shown()[i]?.item_id).filter((x) => x != null);
    await ipc.libPlaylistRemove(p.id, ids as number[]);
  };

  const cover = () => {
    const i = info();
    return coverUrl(i?.cover_path) ?? i?.thumb_url ?? null;
  };

  return (
    <Show when={info() !== undefined} fallback={<LoadingPage title={t("view.playlist")} />}>
      <Show
        when={info()}
        fallback={
          <Dynamic
            component={slot("EmptyState")}
            title={t("playlist.notFoundTitle")}
            message={t("playlist.notFoundMessage")}
          >
            <h1 class="visually-hidden">{t("view.playlist")}</h1>
          </Dynamic>
        }
      >
        {(i) => (
          <>
            <Dynamic
              component={slot("PageHeader")}
              kind="playlist"
              id={i().id}
              title={title()}
              subtitle={[
                t("page.songs", { count: i().track_count }),
                formatLongDuration(i().duration_ms),
              ]
                .filter(Boolean)
                .join(" · ")}
              thumbUrl={cover()}
              meta={i().description ?? undefined}
            >
              <Dynamic
                component={slot("Button")}
                variant="primary"
                disabled={i().track_count === 0}
                onClick={() => play(0, "ordered")}
              >
                {t("page.play")}
              </Dynamic>
              <Dynamic
                component={slot("Button")}
                disabled={i().track_count === 0}
                onClick={() => play(0, "shuffle")}
              >
                {t("page.shuffle")}
              </Dynamic>
              <Show when={readOnly()}>
                <Dynamic component={slot("Button")} onClick={() => void saveCopy()}>
                  {t("playlist.saveCopy")}
                </Dynamic>
              </Show>
              <Show when={i().system === "discover_weekly"}>
                <Dynamic
                  component={slot("Button")}
                  variant="ghost"
                  disabled={refreshing()}
                  onClick={() => void refreshWeekly()}
                >
                  {refreshing() ? t("weekly.refreshing") : t("weekly.refresh")}
                </Dynamic>
              </Show>
              <Show when={!readOnly()}>
                <label data-ui="check" title={t("playlist.keepDownloadedHint")}>
                  <input
                    type="checkbox"
                    checked={i().keep_downloaded}
                    onChange={(e) =>
                      void ipc
                        .libPlaylistSetKeepDownloaded(p.id, e.currentTarget.checked)
                        .then((n) => {
                          if (n > 0) showToast(t("downloads.queued", { count: n }), "success");
                        })
                    }
                  />
                  {t("page.download")}
                </label>
                <Show when={i().smart}>
                  {(rules) => (
                    <Dynamic
                      component={slot("Button")}
                      onClick={() => openSmartEditor({ playlistId: p.id, initial: rules() })}
                    >
                      {t("smart.editRules")}
                    </Dynamic>
                  )}
                </Show>
                <Dynamic component={slot("Button")} onClick={() => setParams({ edit: "1" })}>
                  {t("playlist.edit")}
                </Dynamic>
                <Show when={!i().smart && !i().system}>
                  <Dynamic component={slot("Button")} onClick={() => setSharing(true)}>
                    {t("sharePl.button")}
                  </Dynamic>
                  <SharePlaylistDialog
                    playlistId={p.id}
                    open={sharing()}
                    onClose={() => setSharing(false)}
                  />
                </Show>
                <button
                  type="button"
                  data-ui="icon-button"
                  aria-label={t("common.more")}
                  onClick={(e) => playlistMenu(e, i(), navigate, () => setParams({ edit: "1" }))}
                >
                  …
                </button>
              </Show>
            </Dynamic>

            <Show
              when={i().track_count > 0}
              fallback={
                <Dynamic
                  component={slot("EmptyState")}
                  title={t("playlist.emptyTitle")}
                  message={t("playlist.emptyMessage")}
                />
              }
            >
              <div data-ui="toolbar">
                <input
                  data-ui="input"
                  type="search"
                  placeholder={t("playlist.searchIn")}
                  aria-label={t("playlist.searchIn")}
                  value={query()}
                  onInput={(e) => setQuery(e.currentTarget.value)}
                />
                <label data-ui="select-field">
                  <span class="visually-hidden">{t("library.sortBy")}</span>
                  <select
                    data-ui="select"
                    value={sort()}
                    onChange={(e) => setSort(e.currentTarget.value as PlaylistSort)}
                  >
                    <For each={SORTS}>{(s) => <option value={s.key}>{t(s.label)}</option>}</For>
                  </select>
                </label>
              </div>
              <Show when={shaping()}>
                <Show
                  when={shown().length > 0 || all().length === 0}
                  fallback={
                    <Dynamic
                      component={slot("EmptyState")}
                      title={t("playlist.noMatchTitle")}
                      message={t("playlist.noMatchMessage", { query: query().trim() })}
                    />
                  }
                >
                  <TrackList
                    tracks={shownTracks()}
                    context={context()}
                    label={title()}
                    onPlayIndex={(n) => void playTracks(context(), shownTracks(), n)}
                    menuExtra={
                      fixedItems()
                        ? undefined
                        : (_, indices) => [
                            {
                              id: "remove-from-playlist",
                              label: t("playlist.removeItems"),
                              danger: true,
                              run: () => void removeShown(indices),
                            },
                          ]
                    }
                  />
                </Show>
              </Show>
              <Show when={!shaping()}>
                <TrackList
                  tracks={tracks()}
                  context={context()}
                  label={title()}
                  onRangeChange={list.onRange}
                  loadRows={list.loadRows}
                  onPlayIndex={(n) => play(n, "row")}
                  onReorder={fixedItems() ? undefined : (from, to) => void reorder(from, to)}
                  onDropTracks={
                    fixedItems()
                      ? undefined
                      : (dropped, index) =>
                          void ipc.libPlaylistAdd(p.id, dropped.slice(0, 500), index)
                  }
                  menuExtra={
                    fixedItems()
                      ? undefined
                      : (_, indices) => [
                          {
                            id: "remove-from-playlist",
                            label: t("playlist.removeItems"),
                            danger: true,
                            run: () => void remove(indices),
                          },
                        ]
                  }
                />
              </Show>
            </Show>
            <Show when={!fixedItems()}>
              <PlaylistRecommendations playlist={i()} />
            </Show>
            <Show when={editing() && !readOnly()}>
              <EditDialog info={i()} open={editing()} onClose={closeEdit} />
            </Show>
          </>
        )}
      </Show>
    </Show>
  );
}
