// Command palette (Ctrl+K, docs/specs/ui-shell-and-views.md): one box for
// actions, playlists, library tracks and a YouTube Music search. Keyboard
// only is enough: ↑/↓ to move, Enter to run, Escape to close.
import { useNavigate } from "@solidjs/router";
import {
  createEffect,
  createMemo,
  createResource,
  createSignal,
  For,
  on,
  onCleanup,
  Show,
} from "solid-js";
import { playTracks } from "../hooks/trackActions";
import { locale, type MessageKey, t } from "../i18n";
import { ipc, type Track } from "../ipc";
import { artistNames } from "../lib/format";
import { filterByQuery } from "../lib/fuzzy";
import { playlistTitle } from "../lib/playlistName";
import { NAV_ITEMS } from "../routes";
import { library, toggleLiked } from "../stores/library";
import { player, playerActions } from "../stores/player";
import { settings, updateSettings } from "../stores/settings";
import { closePalette, paletteOpen, togglePanel } from "../stores/ui";
import { THEMES } from "../themes/registry";
import { Icon, type IconName } from "./Icon";

const MAX_PER_GROUP = 6;
const TRACK_DEBOUNCE_MS = 120;

type Group = "actions" | "playlists" | "tracks" | "search";

interface Entry {
  id: string;
  group: Group;
  label: string;
  hint?: string;
  icon: IconName;
  run: () => void;
}

const GROUP_LABEL: Record<Group, MessageKey> = {
  actions: "palette.actions",
  playlists: "palette.playlists",
  tracks: "palette.tracks",
  search: "palette.search",
};

export default function CommandPalette() {
  const navigate = useNavigate();
  const [query, setQuery] = createSignal("");
  const [active, setActive] = createSignal(0);
  const [tracks, setTracks] = createSignal<Track[]>([]);
  let dialog: HTMLDialogElement | undefined;
  let input: HTMLInputElement | undefined;
  let returnFocus: Element | null = null;

  // Theme names come from their manifests (loaded once, on first open).
  const [themes] = createResource(paletteOpen, async () =>
    Promise.all(
      Object.entries(THEMES).map(async ([id, m]) => ({
        id,
        name: (await m.manifest()).default.name,
      })),
    ),
  );

  createEffect(
    on(paletteOpen, (open) => {
      if (!dialog) return;
      if (open && !dialog.open) {
        returnFocus = document.activeElement;
        setQuery("");
        setActive(0);
        dialog.showModal();
        input?.focus();
      } else if (!open && dialog.open) {
        dialog.close();
        (returnFocus as HTMLElement | null)?.focus?.();
      }
    }),
  );

  // Library tracks, searched as you type (debounced, latest answer wins).
  let timer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;
  onCleanup(() => clearTimeout(timer));
  createEffect(
    on(query, (q) => {
      clearTimeout(timer);
      if (!q.trim()) {
        setTracks([]);
        return;
      }
      const mine = ++seq;
      timer = setTimeout(async () => {
        const found = await ipc.libSearch(q, MAX_PER_GROUP).catch(() => [] as Track[]);
        if (mine === seq) setTracks(found);
      }, TRACK_DEBOUNCE_MS);
    }),
  );

  const actions = createMemo((): Entry[] => {
    const lang = locale();
    const current = player.value?.current?.track;
    const go = (href: string) => () => navigate(href);
    const list: Entry[] = [
      {
        id: "toggle",
        group: "actions",
        label: t(player.value?.status === "playing" ? "palette.pause" : "palette.play"),
        icon: "play",
        run: () => void playerActions.toggle(),
      },
      {
        id: "next",
        group: "actions",
        label: t("palette.next"),
        icon: "next",
        run: () => void playerActions.next(),
      },
      {
        id: "previous",
        group: "actions",
        label: t("palette.previous"),
        icon: "previous",
        run: () => void playerActions.previous(),
      },
      {
        id: "shuffle",
        group: "actions",
        label: t(player.value?.shuffle ? "palette.shuffleOff" : "palette.shuffleOn"),
        icon: "shuffle",
        run: () => void playerActions.toggleShuffle(),
      },
      {
        id: "repeat",
        group: "actions",
        label: t("palette.repeat"),
        icon: "repeat",
        run: () => void playerActions.cycleRepeat(),
      },
      {
        id: "mute",
        group: "actions",
        label: t(player.value?.muted ? "palette.unmute" : "palette.mute"),
        icon: "mute",
        run: () => void playerActions.toggleMute(),
      },
      {
        id: "queue",
        group: "actions",
        label: t("palette.queue"),
        icon: "queue",
        run: () => togglePanel("queue"),
      },
      {
        id: "mini",
        group: "actions",
        label: t("mini.open"),
        icon: "nowPlaying",
        run: () => void ipc.miniPlayerToggle(),
      },
      {
        id: "lyrics",
        group: "actions",
        label: t("palette.lyrics"),
        icon: "lyrics",
        run: () => togglePanel("lyrics"),
      },
      {
        id: "eq",
        group: "actions",
        label: t("palette.equalizer"),
        icon: "eq",
        run: () => togglePanel("equalizer"),
      },
      {
        id: "now-playing",
        group: "actions",
        label: t("palette.goTo", { place: t("nav.nowPlaying") }),
        icon: "nowPlaying",
        run: go("/now-playing"),
      },
      ...NAV_ITEMS.map(
        (n): Entry => ({
          id: `go:${n.href}`,
          group: "actions",
          label: t("palette.goTo", { place: t(n.key) }),
          icon: n.icon,
          run: go(n.href),
        }),
      ),
    ];
    if (current) {
      list.splice(2, 0, {
        id: "like",
        group: "actions",
        label: t("palette.like"),
        hint: current.title,
        icon: "heart",
        run: () => void toggleLiked(current),
      });
    }
    const appearance = settings.value?.appearance;
    for (const th of themes() ?? []) {
      if (!appearance || th.id === appearance.theme) continue;
      const name = lang === "en" ? th.name.en : th.name.es;
      list.push({
        id: `theme:${th.id}`,
        group: "actions",
        label: t("palette.theme", { name }),
        icon: "settings",
        run: () => void updateSettings({ appearance: { ...appearance, theme: th.id } }),
      });
    }
    return list;
  });

  const entries = createMemo((): Entry[] => {
    const q = query();
    const acts = filterByQuery(actions(), (e) => e.label, q).slice(0, q ? MAX_PER_GROUP : 8);
    const lists: Entry[] = q.trim()
      ? filterByQuery(library.playlists, playlistTitle, q)
          .slice(0, MAX_PER_GROUP)
          .map((p) => ({
            id: `playlist:${p.id}`,
            group: "playlists",
            label: playlistTitle(p),
            hint: t("page.songs", { count: p.track_count }),
            icon: "library",
            run: () => navigate(`/playlist/${p.id}`),
          }))
      : [];
    const found = tracks();
    const songs: Entry[] = found.map((tr, i) => ({
      id: `track:${tr.video_id}`,
      group: "tracks",
      label: tr.title,
      hint: artistNames(tr),
      icon: "nowPlaying",
      run: () => void playTracks({ kind: "tracks" }, found, i),
    }));
    const remote: Entry[] = q.trim()
      ? [
          {
            id: "search",
            group: "search",
            label: t("palette.searchFor", { query: q.trim() }),
            icon: "search",
            run: () => navigate(`/search?q=${encodeURIComponent(q.trim())}`),
          },
        ]
      : [];
    return [...acts, ...lists, ...songs, ...remote];
  });

  // Keep the highlight on a valid row as results change.
  createEffect(on(entries, (list) => setActive((i) => Math.min(i, Math.max(0, list.length - 1)))));

  const run = (e: Entry | undefined) => {
    if (!e) return;
    closePalette();
    e.run();
  };

  const onKeyDown = (e: KeyboardEvent) => {
    const n = entries().length;
    if (e.key === "ArrowDown" && n) {
      e.preventDefault();
      setActive((i) => (i + 1) % n);
    } else if (e.key === "ArrowUp" && n) {
      e.preventDefault();
      setActive((i) => (i - 1 + n) % n);
    } else if (e.key === "Enter") {
      e.preventDefault();
      run(entries()[active()]);
    }
  };

  // Scroll the highlighted row into view.
  createEffect(
    on(active, (i) =>
      document.getElementById(`palette-${i}`)?.scrollIntoView({ block: "nearest" }),
    ),
  );

  return (
    // The backdrop click lands on the <dialog> itself; Escape is the native `cancel`.
    // biome-ignore lint/a11y/useKeyWithClickEvents: keyboard handled on the input
    <dialog
      ref={dialog}
      data-ui="palette"
      aria-label={t("palette.title")}
      onCancel={(e) => {
        e.preventDefault();
        closePalette();
      }}
      onClick={(e) => {
        if (e.target === dialog) closePalette();
      }}
    >
      <div data-ui="palette-box">
        <div data-ui="palette-input">
          <Icon name="search" />
          <input
            ref={input}
            type="text"
            role="combobox"
            aria-expanded="true"
            aria-controls="palette-list"
            aria-activedescendant={entries().length ? `palette-${active()}` : undefined}
            aria-label={t("palette.title")}
            placeholder={t("palette.placeholder")}
            value={query()}
            onInput={(e) => {
              setQuery(e.currentTarget.value);
              setActive(0);
            }}
            onKeyDown={onKeyDown}
          />
          <kbd>Esc</kbd>
        </div>
        <div
          id="palette-list"
          data-ui="palette-list"
          role="listbox"
          aria-label={t("palette.title")}
        >
          <Show
            when={entries().length > 0}
            fallback={<p data-ui="palette-empty">{t("palette.empty")}</p>}
          >
            <For each={entries()}>
              {(e, i) => (
                <>
                  <Show when={i() === 0 || entries()[i() - 1]?.group !== e.group}>
                    <div data-ui="palette-group" role="presentation">
                      {t(GROUP_LABEL[e.group])}
                    </div>
                  </Show>
                  <div
                    id={`palette-${i()}`}
                    role="option"
                    tabIndex={-1}
                    data-ui="palette-item"
                    aria-selected={i() === active()}
                    onPointerMove={() => setActive(i())}
                    onPointerDown={(ev) => {
                      ev.preventDefault();
                      run(e);
                    }}
                  >
                    <Icon name={e.icon} size={16} />
                    <span data-ui="palette-label">{e.label}</span>
                    <Show when={e.hint}>
                      <span data-ui="palette-hint">{e.hint}</span>
                    </Show>
                  </div>
                </>
              )}
            </For>
          </Show>
        </div>
      </div>
    </dialog>
  );
}
