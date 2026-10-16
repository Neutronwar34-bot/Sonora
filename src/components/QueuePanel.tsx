// Queue panel: now playing, "next in queue" (reorderable by drag) and "next from".
import { createSignal, For, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { addToQueue, readDraggedTracks, TRACKS_MIME } from "../hooks/trackActions";
import { t } from "../i18n";
import { ipc, type PlayContext, type QueueEntry } from "../ipc";
import { artistNames } from "../lib/format";
import { queue } from "../stores/player";
import { slot } from "../themes/registry";
import { Icon } from "./Icon";

const ENTRY_MIME = "application/x-sonora-queue-entry";

export function contextName(c: PlayContext | null | undefined): string {
  if (!c) return "";
  switch (c.kind) {
    case "playlist":
    case "artist":
      return c.name;
    case "album":
      return c.title;
    case "search":
      return t("queue.fromSearch", { query: c.query });
    case "radio":
      return c.seed;
    case "liked":
      return t("nav.liked");
    default:
      return "";
  }
}

function Entry(p: {
  entry: QueueEntry;
  draggable?: boolean;
  index?: number;
  onDropAt?: (entryId: number, index: number) => void;
}) {
  const [over, setOver] = createSignal(false);
  return (
    <li
      data-ui="queue-entry"
      data-drop-over={over() || undefined}
      draggable={p.draggable}
      onDragStart={(e) => e.dataTransfer?.setData(ENTRY_MIME, String(p.entry.entry_id))}
      onDragOver={(e) => {
        if (p.onDropAt && e.dataTransfer?.types.includes(ENTRY_MIME)) {
          e.preventDefault();
          setOver(true);
        }
      }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => {
        setOver(false);
        const id = Number(e.dataTransfer?.getData(ENTRY_MIME));
        if (p.onDropAt && Number.isFinite(id) && p.index != null) {
          e.preventDefault();
          p.onDropAt(id, p.index);
        }
      }}
    >
      <Dynamic
        component={slot("CoverArt")}
        url={p.entry.track.thumbnail?.url ?? null}
        size={40}
        alt=""
      />
      <span data-ui="title-stack">
        <span data-ui="track-title">
          {p.entry.track.title}
          <Show when={p.entry.recommended}>
            <span data-ui="smart-mark" title={t("queue.recommended")}>
              {" "}
              ✦
            </span>
          </Show>
        </span>
        <span data-ui="track-artists">{artistNames(p.entry.track)}</span>
      </span>
      <Show when={p.draggable}>
        <button
          type="button"
          data-ui="icon-button"
          aria-label={t("queue.remove")}
          aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
          title={t("queue.moveHint")}
          onClick={() => void ipc.queueRemove([p.entry.entry_id])}
          onKeyDown={(e) => {
            // Keyboard alternative to dragging: Alt+↑/↓ moves the entry.
            if (!e.altKey || p.index == null) return;
            if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
            e.preventDefault();
            const to = p.index + (e.key === "ArrowUp" ? -1 : 1);
            if (to >= 0) void ipc.queueMove(p.entry.entry_id, to);
          }}
        >
          <Icon name="close" size={16} />
        </button>
      </Show>
    </li>
  );
}

export default function QueuePanel() {
  const q = () => queue.value;
  const [dropping, setDropping] = createSignal(false);
  const move = (entryId: number, index: number) => void ipc.queueMove(entryId, index);

  return (
    <section
      data-ui="queue-panel"
      aria-label={t("queue.title")}
      data-dropping={dropping() || undefined}
      onDragOver={(e) => {
        if (e.dataTransfer?.types.includes(TRACKS_MIME)) {
          e.preventDefault();
          setDropping(true);
        }
      }}
      onDragLeave={() => setDropping(false)}
      onDrop={(e) => {
        setDropping(false);
        const tracks = readDraggedTracks(e);
        if (tracks?.length) {
          e.preventDefault();
          void addToQueue(tracks);
        }
      }}
    >
      <h2 data-ui="panel-title">{t("queue.title")}</h2>
      <Show when={q()?.current}>
        {(cur) => (
          <>
            <h3 data-ui="panel-subtitle">{t("queue.nowPlaying")}</h3>
            <ul data-ui="queue-list">
              <Entry entry={cur()} />
            </ul>
          </>
        )}
      </Show>
      <Show when={(q()?.next_up.length ?? 0) > 0}>
        <div data-ui="panel-row">
          <h3 data-ui="panel-subtitle">{t("queue.nextUp")}</h3>
          <button type="button" data-ui="link-button" onClick={() => void ipc.queueClear()}>
            {t("queue.clear")}
          </button>
        </div>
        <ul data-ui="queue-list">
          <For each={q()?.next_up}>
            {(e, i) => <Entry entry={e} draggable index={i()} onDropAt={move} />}
          </For>
        </ul>
      </Show>
      <Show when={(q()?.next_from_context.length ?? 0) > 0}>
        <h3 data-ui="panel-subtitle">{t("queue.nextFrom", { name: contextName(q()?.context) })}</h3>
        <ul data-ui="queue-list">
          <For each={q()?.next_from_context}>{(e) => <Entry entry={e} />}</For>
        </ul>
      </Show>
      <Show when={!q()?.current && !q()?.next_up.length}>
        <Dynamic
          component={slot("EmptyState")}
          title={t("queue.emptyTitle")}
          message={t("queue.emptyMessage")}
        />
      </Show>
    </section>
  );
}
