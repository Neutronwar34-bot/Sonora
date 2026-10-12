// Virtualized track list (see docs/specs/ui-shell-and-views.md, "Lista de pistas").
// Fixed row height from the theme manifest; the page's content region scrolls.
// Lists can be sparse (rows loaded by ranges): holes render as empty rows.
import { useNavigate } from "@solidjs/router";
import { createVirtualizer } from "@tanstack/solid-virtual";
import { createEffect, createMemo, createSignal, For, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import {
  clickRow,
  emptySelection,
  moveFocus,
  type SelectionState,
  selectAll,
  selectedIndices,
} from "../hooks/selection";
import {
  addToQueue,
  openTrackMenu,
  playNext,
  playTracks,
  readDraggedTracks,
  TRACKS_MIME,
} from "../hooks/trackActions";
import { t } from "../i18n";
import type { PlayContext, Track } from "../ipc";
import { toTrackView } from "../lib/format";
import { isAndroid, isTap } from "../lib/platform";
import { downloadedIds, downloadTracks } from "../stores/downloads";
import { likedIds, toggleLiked } from "../stores/library";
import { player } from "../stores/player";
import { stamp } from "../stores/stamp";
import type { MenuItem } from "../stores/ui";
import { activeTheme, slot } from "../themes/registry";

/** Drag payload for reordering inside the same list: `{ list, indices }`. */
const ROWS_MIME = "application/x-sonora-rows";

export interface TrackListProps {
  /** Rows; `undefined` entries are not loaded yet (see `onRangeChange`). */
  tracks: (Track | undefined)[];
  context: PlayContext;
  label: string;
  /** Extra context-menu items for the selection (e.g. "remove from playlist"). */
  menuExtra?: (tracks: Track[], indices: number[]) => MenuItem[];
  header?: boolean;
  /** Called when the list is scrolled near its end (pagination). */
  onEndReached?: () => void;
  /** Called with the visible index range (inclusive) for lists loaded by ranges. */
  onRangeChange?: (start: number, end: number) => void;
  /** Loads the rows of `[from, to)` that aren't loaded yet (selections of paged lists). */
  loadRows?: (from: number, to: number) => Promise<void>;
  /** Overrides playing from a row (e.g. to load the rows around it first). */
  onPlayIndex?: (index: number) => void;
  /** Enables drag-reordering: move rows `from` so they land before `to`. */
  onReorder?: (from: number[], to: number) => void;
  /** Accepts tracks dropped from elsewhere, inserted before `index`. */
  onDropTracks?: (tracks: Track[], index: number) => void;
}

let listSeq = 0;

export default function TrackList(props: TrackListProps) {
  const listId = `tracklist-${++listSeq}`;
  const navigate = useNavigate();
  const [sel, setSel] = createSignal<SelectionState>(emptySelection);
  const [dropAt, setDropAt] = createSignal<number | null>(null);
  const rowHeight = () => activeTheme()?.manifest.rowHeight ?? 56;
  let ref: HTMLDivElement | undefined;
  const [scrollEl, setScrollEl] = createSignal<HTMLElement | null>(null);
  const [margin, setMargin] = createSignal(0);

  onMount(() => {
    const el = ref?.closest<HTMLElement>("[data-scroll]") ?? null;
    setScrollEl(el);
    if (el && ref) {
      setMargin(ref.getBoundingClientRect().top - el.getBoundingClientRect().top + el.scrollTop);
    }
  });

  const virtualizer = createVirtualizer({
    get count() {
      return props.tracks.length;
    },
    getScrollElement: () => scrollEl(),
    estimateSize: () => rowHeight(),
    overscan: 12,
    get scrollMargin() {
      return margin();
    },
  });

  const playingId = createMemo(() => player.value?.current?.track.video_id);
  const selectedTracks = () =>
    selectedIndices(sel())
      .map((i) => props.tracks[i])
      .filter((x): x is Track => !!x);

  const play = (index: number) => {
    if (props.onPlayIndex) return props.onPlayIndex(index);
    const loaded = props.tracks.filter((x): x is Track => !!x);
    const target = props.tracks[index];
    if (!target) return;
    void playTracks(props.context, loaded, loaded.indexOf(target));
  };

  /** Loads unloaded selected rows first, so "select all" acts on every row. */
  const loadSelected = async () => {
    const rows = selectedIndices(sel());
    if (!props.loadRows || rows.every((i) => props.tracks[i])) return;
    await props.loadRows(rows[0] ?? 0, (rows[rows.length - 1] ?? 0) + 1);
  };

  const menu = async (e: MouseEvent, index: number) => {
    e.preventDefault(); // before any await, or the WebView shows its own menu
    if (!sel().selected.has(index)) setSel(clickRow(sel(), index));
    await loadSelected();
    const tracks = selectedTracks();
    openTrackMenu(e, tracks, {
      navigate,
      extra: props.menuExtra?.(tracks, selectedIndices(sel())),
    });
  };

  const focusRow = (i: number) => {
    if (i < 0 || i >= props.tracks.length) return;
    setSel({ selected: new Set([i]), anchor: i, focus: i });
    virtualizer.scrollToIndex(i, { align: "auto" });
  };

  // Vim-style keys, for themes whose shell is the text variant (Terminal).
  const vimKeys = () => !!activeTheme()?.manifest.shellOptions.text;
  let lastG = 0;
  const onVimKey = (e: KeyboardEvent): boolean => {
    if (!vimKeys() || e.ctrlKey || e.metaKey || e.altKey) return false;
    const tracks = selectedTracks();
    switch (e.key) {
      case "j":
      case "k": {
        const next = moveFocus(sel(), e.key === "j" ? 1 : -1, props.tracks.length, false);
        setSel(next);
        if (next.focus != null) virtualizer.scrollToIndex(next.focus, { align: "auto" });
        return true;
      }
      case "G":
        focusRow(props.tracks.length - 1);
        return true;
      case "g": {
        const now = performance.now();
        if (now - lastG < 600) focusRow(0);
        lastG = now;
        return true;
      }
      case "a":
        if (tracks.length) void addToQueue(tracks);
        return true;
      case "n":
        if (tracks.length) void playNext(tracks);
        return true;
      case "l":
        for (const tr of tracks) void toggleLiked(tr);
        return true;
      case "d":
        if (tracks.length) void downloadTracks(tracks);
        return true;
      default:
        return false;
    }
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const count = props.tracks.length;
    const focus = sel().focus;
    if (onVimKey(e)) {
      e.preventDefault();
      return;
    }
    if (e.key === "Home" || e.key === "End") {
      e.preventDefault();
      focusRow(e.key === "Home" ? 0 : count - 1);
      return;
    }
    if ((e.key === "ArrowDown" || e.key === "ArrowUp") && e.altKey && props.onReorder) {
      // Keyboard reordering: move the selected rows one step.
      e.preventDefault();
      const rows = selectedIndices(sel());
      if (rows.length === 0) return;
      const down = e.key === "ArrowDown";
      const first = rows[0] as number;
      const last = rows[rows.length - 1] as number;
      if ((down && last >= count - 1) || (!down && first <= 0)) return;
      props.onReorder(rows, down ? last + 2 : first - 1);
      const shifted = rows.map((i) => i + (down ? 1 : -1));
      setSel({
        selected: new Set(shifted),
        anchor: shifted[0] ?? null,
        focus: (focus ?? first) + (down ? 1 : -1),
      });
      return;
    }
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const next = moveFocus(sel(), e.key === "ArrowDown" ? 1 : -1, count, e.shiftKey);
      setSel(next);
      if (next.focus != null) virtualizer.scrollToIndex(next.focus, { align: "auto" });
    } else if (e.key === "Enter" && focus != null) {
      play(focus);
    } else if (e.key.toLowerCase() === "a" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      setSel(selectAll(count));
    } else if ((e.key === "ContextMenu" || (e.shiftKey && e.key === "F10")) && focus != null) {
      e.preventDefault();
      const row = ref?.querySelector<HTMLElement>(`[data-index="${focus}"]`);
      const r = row?.getBoundingClientRect();
      menu(
        new MouseEvent("contextmenu", {
          clientX: (r?.left ?? 0) + 48,
          clientY: (r?.bottom ?? 0) - 4,
        }),
        focus,
      );
    }
  };

  const onDragStart = (e: DragEvent, index: number) => {
    if (!sel().selected.has(index)) setSel(clickRow(sel(), index));
    const tracks = selectedTracks();
    e.dataTransfer?.setData(TRACKS_MIME, JSON.stringify(tracks));
    e.dataTransfer?.setData("text/plain", tracks.map((x) => x.title).join("\n"));
    if (props.onReorder) {
      e.dataTransfer?.setData(
        ROWS_MIME,
        JSON.stringify({ list: listId, indices: selectedIndices(sel()) }),
      );
    }
    if (e.dataTransfer) e.dataTransfer.effectAllowed = props.onReorder ? "copyMove" : "copy";
  };

  const accepts = (e: DragEvent) => {
    const types = e.dataTransfer?.types ?? [];
    return (
      (!!props.onReorder && types.includes(ROWS_MIME)) ||
      (!!props.onDropTracks && types.includes(TRACKS_MIME))
    );
  };

  /** Row the drop lands before: the hovered row, or the next one past its middle. */
  const dropIndex = (e: DragEvent, index: number) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    return e.clientY > r.top + r.height / 2 ? index + 1 : index;
  };

  const onDragOver = (e: DragEvent, index: number) => {
    if (!accepts(e)) return;
    e.preventDefault();
    const internal = e.dataTransfer?.types.includes(ROWS_MIME);
    if (e.dataTransfer) e.dataTransfer.dropEffect = internal ? "move" : "copy";
    setDropAt(dropIndex(e, index));
  };

  const onDrop = (e: DragEvent, index: number) => {
    if (!accepts(e)) return;
    e.preventDefault();
    const to = dropIndex(e, index);
    setDropAt(null);
    const rows = e.dataTransfer?.getData(ROWS_MIME);
    if (rows && props.onReorder) {
      try {
        const payload = JSON.parse(rows) as { list: string; indices: number[] };
        if (payload.list === listId) {
          props.onReorder(payload.indices, to);
          setSel(emptySelection);
          return;
        }
      } catch {
        // Fall through to a plain track drop.
      }
    }
    const tracks = readDraggedTracks(e) ?? [];
    if (tracks.length > 0) props.onDropTracks?.(tracks, to);
  };

  // Near the end: ask for the next page. Also report the visible range.
  createEffect(() => {
    const items = virtualizer.getVirtualItems();
    const first = items[0];
    const last = items[items.length - 1];
    if (first && last) props.onRangeChange?.(first.index, last.index);
    if (last && last.index >= props.tracks.length - 10) props.onEndReached?.();
  });

  const rowId = (i: number) => `${listId}-row-${i}`;

  return (
    <div
      data-ui="track-list"
      role="listbox"
      aria-label={props.label}
      aria-multiselectable="true"
      aria-keyshortcuts={props.onReorder ? "Alt+ArrowUp Alt+ArrowDown" : undefined}
      title={props.onReorder ? t("list.reorderHint") : undefined}
      aria-activedescendant={sel().focus != null ? rowId(sel().focus as number) : undefined}
      tabIndex={0}
      onKeyDown={onKeyDown}
      onDragLeave={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setDropAt(null);
      }}
    >
      <Show when={props.header !== false}>
        <Dynamic
          component={slot("TrackListHeader")}
          columns={["#", t("list.title"), t("list.album"), t("list.duration")]}
        />
      </Show>
      <div ref={ref} style={{ height: `${virtualizer.getTotalSize()}px`, position: "relative" }}>
        <For each={virtualizer.getVirtualItems()}>
          {(item) => {
            const track = () => props.tracks[item.index];
            const style = () => ({
              position: "absolute" as const,
              top: "0",
              left: "0",
              width: "100%",
              height: `${rowHeight()}px`,
              transform: `translateY(${item.start - margin()}px)`,
            });
            return (
              <Show
                when={track()}
                fallback={<div data-ui="row-placeholder" aria-hidden="true" style={style()} />}
              >
                {(tr) => (
                  // biome-ignore lint/a11y/useKeyWithClickEvents: keyboard is handled by the listbox via aria-activedescendant
                  <div
                    id={rowId(item.index)}
                    role="option"
                    tabIndex={-1}
                    aria-selected={sel().selected.has(item.index)}
                    aria-posinset={item.index + 1}
                    aria-setsize={props.tracks.length}
                    data-index={item.index}
                    data-focus={sel().focus === item.index}
                    data-drop-before={dropAt() === item.index || undefined}
                    data-drop-after={
                      (dropAt() === props.tracks.length &&
                        item.index === props.tracks.length - 1) ||
                      undefined
                    }
                    draggable={isAndroid ? undefined : "true"}
                    onDragStart={(e) => onDragStart(e, item.index)}
                    onDragOver={(e) => onDragOver(e, item.index)}
                    onDrop={(e) => onDrop(e, item.index)}
                    onDragEnd={() => setDropAt(null)}
                    onClick={(e) => {
                      // A tap plays at once; the mouse selects (double click plays).
                      if (isTap(e) && !e.ctrlKey && !e.shiftKey) {
                        play(item.index);
                        return;
                      }
                      setSel(
                        clickRow(sel(), item.index, {
                          ctrl: e.ctrlKey || e.metaKey,
                          shift: e.shiftKey,
                        }),
                      );
                    }}
                    onDblClick={() => play(item.index)}
                    onContextMenu={(e) => menu(e, item.index)}
                    style={style()}
                  >
                    <Dynamic
                      component={slot("TrackRow")}
                      track={toTrackView(tr(), {
                        liked: likedIds().has(tr().video_id),
                        downloaded: downloadedIds().has(tr().video_id),
                      })}
                      index={item.index}
                      playing={playingId() === tr().video_id}
                      selected={sel().selected.has(item.index)}
                      onPlay={() => play(item.index)}
                      onSelect={(e: MouseEvent) =>
                        setSel(
                          clickRow(sel(), item.index, {
                            ctrl: e.ctrlKey || e.metaKey,
                            shift: e.shiftKey,
                          }),
                        )
                      }
                      onContextMenu={(e: MouseEvent) => menu(e, item.index)}
                      onLike={() => void toggleLiked(tr())}
                    />
                    <Show when={stamp()?.trackId === tr().video_id && stamp()} keyed>
                      {(st) => (
                        <span data-ui="stamp" aria-hidden="true">
                          {t(st.label)}
                        </span>
                      )}
                    </Show>
                  </div>
                )}
              </Show>
            );
          }}
        </For>
      </div>
    </div>
  );
}
