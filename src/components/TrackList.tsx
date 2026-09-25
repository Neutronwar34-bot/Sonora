// Virtualized track list (see docs/specs/ui-shell-and-views.md, "Lista de pistas").
// Fixed row height from the theme manifest; the page's content region scrolls.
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
import { openTrackMenu, playTracks, TRACKS_MIME } from "../hooks/trackActions";
import { t } from "../i18n";
import type { PlayContext, Track } from "../ipc";
import { toTrackView } from "../lib/format";
import { player } from "../stores/player";
import type { MenuItem } from "../stores/ui";
import { activeTheme, slot } from "../themes/registry";

export interface TrackListProps {
  tracks: Track[];
  context: PlayContext;
  label: string;
  /** Extra context-menu items for the selection (e.g. "remove from playlist"). */
  menuExtra?: (tracks: Track[]) => MenuItem[];
  header?: boolean;
  /** Called when the list is scrolled near its end (pagination). */
  onEndReached?: () => void;
}

let listSeq = 0;

export default function TrackList(props: TrackListProps) {
  const listId = `tracklist-${++listSeq}`;
  const navigate = useNavigate();
  const [sel, setSel] = createSignal<SelectionState>(emptySelection);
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

  const play = (index: number) => void playTracks(props.context, props.tracks, index);

  const menu = (e: MouseEvent, index: number) => {
    if (!sel().selected.has(index)) setSel(clickRow(sel(), index));
    const tracks = selectedTracks();
    openTrackMenu(e, tracks, { navigate, extra: props.menuExtra?.(tracks) });
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const count = props.tracks.length;
    const focus = sel().focus;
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
    if (e.dataTransfer) e.dataTransfer.effectAllowed = "copy";
  };

  // Near the end: ask for the next page.
  createEffect(() => {
    const items = virtualizer.getVirtualItems();
    const last = items[items.length - 1];
    if (last && last.index >= props.tracks.length - 10) props.onEndReached?.();
  });

  const rowId = (i: number) => `${listId}-row-${i}`;

  return (
    <div
      data-ui="track-list"
      role="listbox"
      aria-label={props.label}
      aria-multiselectable="true"
      aria-activedescendant={sel().focus != null ? rowId(sel().focus as number) : undefined}
      tabIndex={0}
      onKeyDown={onKeyDown}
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
            return (
              <Show when={track()}>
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
                    draggable="true"
                    onDragStart={(e) => onDragStart(e, item.index)}
                    onClick={(e) =>
                      setSel(
                        clickRow(sel(), item.index, {
                          ctrl: e.ctrlKey || e.metaKey,
                          shift: e.shiftKey,
                        }),
                      )
                    }
                    onDblClick={() => play(item.index)}
                    onContextMenu={(e) => menu(e, item.index)}
                    style={{
                      position: "absolute",
                      top: 0,
                      left: 0,
                      width: "100%",
                      height: `${rowHeight()}px`,
                      transform: `translateY(${item.start - margin()}px)`,
                    }}
                  >
                    <Dynamic
                      component={slot("TrackRow")}
                      track={toTrackView(tr())}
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
                    />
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
