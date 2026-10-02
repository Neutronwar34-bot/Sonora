// `windows` shell (docs/themes/08-win95.md): a desktop with icons, movable
// and resizable windows (Explorer with the current view and the playlist
// tree, Player, and the open side panel), a taskbar with Start menu, window
// buttons, volume and clock. `shellOptions.chrome`: "classic" (Win95) or
// "floating" (Vaporwave). Positions are saved per theme.
import { useLocation, useNavigate } from "@solidjs/router";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  createEffect,
  createMemo,
  createSignal,
  For,
  type JSX,
  onCleanup,
  onMount,
  Show,
} from "solid-js";
import { Dynamic } from "solid-js/web";
import { type MessageKey, t } from "../../i18n";
import { ipc } from "../../ipc";
import { NAV_ITEMS } from "../../routes";
import { paletteColors } from "../../stores/palette";
import { player, playerActions } from "../../stores/player";
import { settings } from "../../stores/settings";
import {
  type MenuItem,
  openContextMenu,
  rightPanel,
  togglePalette,
  togglePanel,
} from "../../stores/ui";
import { activeTheme, slot } from "../../themes/registry";
import type { ShellProps } from "../classic/ClassicShell";
import { createWindowManager, nextInCycle, type WindowManager, type WinId } from "./wm";
import "./windows.css";
import { isTap } from "../../lib/platform";

function ShellIcon(p: { name: string; size: 16 | 32 }) {
  return <Dynamic component={slot("ShellIcon")} name={p.name} size={p.size} />;
}

function Window(p: {
  id: WinId;
  wm: WindowManager;
  title: string;
  icon: string;
  onClose: () => void;
  menubar?: JSX.Element;
  children: JSX.Element;
}) {
  const s = () => p.wm.state.wins[p.id];
  const [drag, setDrag] = createSignal<{ dx: number; dy: number } | null>(null);
  const [size, setSize] = createSignal<{ w: number; h: number } | null>(null);
  let start = { x: 0, y: 0 };

  const onTitleDown = (e: PointerEvent) => {
    p.wm.focus(p.id);
    if (s().maximized || (e.target as HTMLElement).closest("button")) return;
    start = { x: e.clientX, y: e.clientY };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    setDrag({ dx: 0, dy: 0 });
  };
  const onTitleMove = (e: PointerEvent) => {
    if (drag()) setDrag({ dx: e.clientX - start.x, dy: e.clientY - start.y });
  };
  const onTitleUp = () => {
    const d = drag();
    if (!d) return;
    setDrag(null);
    if (d.dx || d.dy) p.wm.moveTo(p.id, s().x + d.dx, s().y + d.dy);
  };
  const onGripDown = (e: PointerEvent) => {
    e.stopPropagation();
    p.wm.focus(p.id);
    start = { x: e.clientX, y: e.clientY };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    setSize({ w: s().w, h: s().h });
  };
  const onGripMove = (e: PointerEvent) => {
    if (size()) setSize({ w: s().w + e.clientX - start.x, h: s().h + e.clientY - start.y });
  };
  const onGripUp = () => {
    const z = size();
    if (!z) return;
    setSize(null);
    p.wm.resizeTo(p.id, z.w, z.h);
  };

  const style = (): JSX.CSSProperties => {
    const d = drag();
    const z = size();
    return s().maximized
      ? { "z-index": p.wm.z(p.id) }
      : {
          left: `${s().x}px`,
          top: `${s().y}px`,
          width: `${z?.w ?? s().w}px`,
          height: `${z?.h ?? s().h}px`,
          "z-index": p.wm.z(p.id),
          // Only the window being dragged gets its own layer, and only meanwhile.
          transform: d ? `translate(${d.dx}px, ${d.dy}px)` : undefined,
          "will-change": d ? "transform" : undefined,
        };
  };

  return (
    <Show when={!s().minimized}>
      <section
        data-ui="window"
        data-window={p.id}
        data-active={p.wm.front() === p.id || undefined}
        data-maximized={s().maximized || undefined}
        aria-label={p.title}
        style={style()}
        onPointerDown={() => p.wm.focus(p.id)}
      >
        {/* Pointer dragging only; from the keyboard, windows are maximized with
            their button, cycled with Ctrl+Tab and rearranged from View. */}
        {/* biome-ignore lint/a11y/noStaticElementInteractions: see above */}
        <header
          data-ui="window-titlebar"
          onPointerDown={onTitleDown}
          onPointerMove={onTitleMove}
          onPointerUp={onTitleUp}
          onDblClick={() => p.wm.toggleMaximize(p.id)}
        >
          <ShellIcon name={p.icon} size={16} />
          <span data-ui="window-title">{p.title}</span>
          <div data-ui="window-controls">
            <button
              type="button"
              data-ui="window-button"
              data-action="minimize"
              aria-label={t("win.minimize")}
              onClick={() => p.wm.minimize(p.id)}
            />
            <button
              type="button"
              data-ui="window-button"
              data-action="maximize"
              aria-label={s().maximized ? t("win.restore") : t("win.maximize")}
              onClick={() => p.wm.toggleMaximize(p.id)}
            />
            <button
              type="button"
              data-ui="window-button"
              data-action="close"
              aria-label={t("win.close")}
              onClick={() => p.onClose()}
            />
          </div>
        </header>
        {p.menubar}
        <div data-ui="window-body">{p.children}</div>
        <Show when={!s().maximized}>
          <div
            data-ui="window-resize"
            aria-hidden="true"
            onPointerDown={onGripDown}
            onPointerMove={onGripMove}
            onPointerUp={onGripUp}
          />
        </Show>
      </section>
    </Show>
  );
}

/** A menu bar whose menus open as context menus with real actions. */
function MenuBar(p: { menus: { label: string; items: () => MenuItem[] }[] }) {
  return (
    <div data-ui="window-menubar" role="menubar">
      <For each={p.menus}>
        {(m) => (
          <button
            type="button"
            role="menuitem"
            aria-haspopup="menu"
            data-ui="window-menu"
            onClick={(e) => {
              const r = e.currentTarget.getBoundingClientRect();
              openContextMenu({ x: r.left, y: r.bottom }, m.items());
            }}
          >
            {m.label}
          </button>
        )}
      </For>
    </div>
  );
}

function Clock() {
  const format = () =>
    new Date().toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  const [now, setNow] = createSignal(format());
  const timer = setInterval(() => setNow(format()), 15_000);
  onCleanup(() => clearInterval(timer));
  return (
    <time data-ui="tray-clock" title={t("win.clock")}>
      {now()}
    </time>
  );
}

function Volume() {
  const [open, setOpen] = createSignal(false);
  const volume = () => Math.round((player.value?.volume ?? 0.8) * 100);
  return (
    <div data-ui="tray-volume">
      <button
        type="button"
        data-ui="tray-button"
        aria-label={t("player.volume")}
        aria-expanded={open()}
        onClick={() => setOpen((o) => !o)}
      >
        <ShellIcon name={player.value?.muted ? "mute" : "volume"} size={16} />
      </button>
      <Show when={open()}>
        <div data-ui="tray-popup">
          <input
            type="range"
            min={0}
            max={100}
            value={volume()}
            aria-label={t("player.volume")}
            onInput={(e) => void playerActions.setVolume(Number(e.currentTarget.value) / 100)}
          />
          <label data-ui="check-row">
            <input
              type="checkbox"
              checked={player.value?.muted ?? false}
              onChange={() => void playerActions.toggleMute()}
            />
            {t("win.mute")}
          </label>
        </div>
      </Show>
    </div>
  );
}

const PANEL_TITLE: Record<string, MessageKey> = {
  queue: "queue.title",
  lyrics: "lyrics.title",
  equalizer: "eq.title",
};

export default function WindowsShell(props: ShellProps) {
  const navigate = useNavigate();
  const location = useLocation();
  const [viewport, setViewport] = createSignal({
    width: window.innerWidth,
    height: window.innerHeight,
  });
  const wm = createWindowManager(() => activeTheme()?.manifest.id ?? "windows", viewport);
  const [startOpen, setStartOpen] = createSignal(false);
  const [shutdown, setShutdown] = createSignal(false);
  const chrome = () => String(activeTheme()?.manifest.shellOptions.chrome ?? "classic");
  // `taskbar: false` (Vaporwave): minimized windows float as icons at the bottom.
  const hasTaskbar = () => activeTheme()?.manifest.shellOptions.taskbar !== false;

  const section = createMemo(() => {
    const path = location.pathname;
    const item = [...NAV_ITEMS]
      .sort((a, b) => b.href.length - a.href.length)
      .find((i) => (i.href === "/" ? path === "/" : path.startsWith(i.href)));
    return item ?? NAV_ITEMS[0];
  });

  const go = (href: string) => {
    setStartOpen(false);
    navigate(href);
    wm.focus("explorer");
  };

  // The panel window follows the app's right panel (queue, lyrics, EQ).
  createEffect(() => {
    if (rightPanel()) wm.focus("panel");
  });

  onMount(() => {
    const onResize = () => {
      setViewport({ width: window.innerWidth, height: window.innerHeight });
      wm.refit();
    };
    // Ctrl+Tab cycles the windows, like Alt+Tab on the desktop.
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.key === "Tab") {
        e.preventDefault();
        const visible = (id: WinId) =>
          !wm.state.wins[id].minimized && (id !== "panel" || !!props.panel);
        const next = nextInCycle(wm.state.order, visible);
        if (next) wm.focus(next);
      } else if (e.key === "Escape" && startOpen()) {
        setStartOpen(false);
      }
    };
    window.addEventListener("resize", onResize);
    document.addEventListener("keydown", onKey);
    onCleanup(() => {
      window.removeEventListener("resize", onResize);
      document.removeEventListener("keydown", onKey);
    });
  });

  const playbackItems = (): MenuItem[] => [
    {
      id: "toggle",
      label: player.value?.status === "playing" ? t("player.pause") : t("player.play"),
      run: () => void playerActions.toggle(),
    },
    { id: "next", label: t("player.next"), run: () => void playerActions.next() },
    { id: "previous", label: t("player.previous"), run: () => void playerActions.previous() },
    { id: "shuffle", label: t("player.shuffle"), run: () => void playerActions.toggleShuffle() },
    { id: "repeat", label: t("palette.repeat"), run: () => void playerActions.cycleRepeat() },
    {
      id: "mute",
      label: player.value?.muted ? t("player.unmute") : t("player.mute"),
      run: () => void playerActions.toggleMute(),
    },
  ];

  const menus = () => [
    {
      label: t("win.menu.file"),
      items: (): MenuItem[] => [
        { id: "import", label: t("win.importPlaylist"), run: () => void ipc.libPlaylistImport() },
        { id: "sync", label: t("nav.sync"), run: () => go("/sync") },
        { id: "exit", label: t("win.shutdown"), run: () => setShutdown(true) },
      ],
    },
    {
      label: t("win.menu.edit"),
      items: (): MenuItem[] => [
        { id: "search", label: t("nav.search"), run: () => go("/search") },
        { id: "palette", label: t("palette.title"), run: () => togglePalette() },
      ],
    },
    {
      label: t("win.menu.view"),
      items: (): MenuItem[] => [
        ...NAV_ITEMS.map((n) => ({ id: n.href, label: t(n.key), run: () => go(n.href) })),
        { id: "queue", label: t("queue.title"), run: () => togglePanel("queue") },
        { id: "lyrics", label: t("lyrics.title"), run: () => togglePanel("lyrics") },
        { id: "eq", label: t("eq.title"), run: () => togglePanel("equalizer") },
        { id: "reset", label: t("win.resetLayout"), run: () => wm.reset() },
      ],
    },
    { label: t("win.menu.playback"), items: playbackItems },
    {
      label: t("win.menu.help"),
      items: (): MenuItem[] => [
        { id: "palette", label: t("palette.title"), run: () => togglePalette() },
        { id: "settings", label: t("nav.settings"), run: () => go("/settings") },
      ],
    },
  ];

  const desktopIcons: { icon: string; key: MessageKey; href: string }[] = [
    { icon: "library", key: "win.desktop.playlists", href: "/library" },
    { icon: "heart", key: "nav.liked", href: "/liked" },
    { icon: "download", key: "nav.downloads", href: "/downloads" },
    { icon: "search", key: "nav.search", href: "/search" },
  ];

  const startItems: { icon: string; key: MessageKey; href: string }[] = [
    { icon: "library", key: "nav.library", href: "/library" },
    { icon: "search", key: "nav.search", href: "/search" },
    { icon: "download", key: "nav.downloads", href: "/downloads" },
    { icon: "sync", key: "nav.sync", href: "/sync" },
    { icon: "chart", key: "nav.stats", href: "/stats" },
    { icon: "users", key: "nav.friends", href: "/friends" },
    { icon: "settings", key: "win.controlPanel", href: "/settings" },
  ];

  const taskButtons = (): { id: WinId; title: string; icon: string }[] => [
    { id: "explorer", title: t(section().key), icon: section().icon },
    { id: "player", title: t("win.player"), icon: "nowPlaying" },
    ...(props.panel
      ? [
          {
            id: "panel" as const,
            title: t(PANEL_TITLE[rightPanel() ?? "queue"] ?? "queue.title"),
            icon:
              rightPanel() === "equalizer" ? "eq" : rightPanel() === "lyrics" ? "lyrics" : "queue",
          },
        ]
      : []),
  ];

  return (
    <div
      data-shell="windows"
      data-chrome={chrome()}
      data-taskbar={hasTaskbar() ? undefined : "none"}
    >
      <div
        data-region="desktop"
        onPointerDown={(e) => {
          if (e.target === e.currentTarget) setStartOpen(false);
        }}
      >
        <Dynamic
          component={slot("DesktopBackdrop")}
          slowed={(settings.value?.playback.speed ?? 1) < 1}
          coverUrl={player.value?.current?.track.thumbnail?.url ?? null}
          colors={paletteColors()}
        />
        <ul data-ui="desktop-icons" aria-label={t("win.desktop")}>
          <For each={desktopIcons}>
            {(d) => (
              <li>
                <button
                  type="button"
                  data-ui="desktop-icon"
                  onClick={(e) => isTap(e) && go(d.href)}
                  onDblClick={() => go(d.href)}
                  onKeyDown={(e) => e.key === "Enter" && go(d.href)}
                >
                  <ShellIcon name={d.icon} size={32} />
                  <span>{t(d.key)}</span>
                </button>
              </li>
            )}
          </For>
        </ul>

        <Window
          id="explorer"
          wm={wm}
          title={t(section().key)}
          icon={section().icon}
          onClose={() => wm.minimize("explorer")}
          menubar={<MenuBar menus={menus()} />}
        >
          <div data-ui="explorer">
            <nav data-region="nav" aria-label={t("nav.main")}>
              {props.nav}
            </nav>
            <main data-region="content" data-scroll>
              {props.children}
            </main>
          </div>
        </Window>

        <Window
          id="player"
          wm={wm}
          title={t("win.player")}
          icon="nowPlaying"
          onClose={() => wm.minimize("player")}
        >
          <section data-region="player" aria-label={t("player.region")}>
            {props.player}
          </section>
        </Window>

        <Show when={props.panel}>
          <Window
            id="panel"
            wm={wm}
            title={t(PANEL_TITLE[rightPanel() ?? "queue"] ?? "queue.title")}
            icon="queue"
            onClose={() => {
              const open = rightPanel();
              if (open) togglePanel(open);
            }}
          >
            <aside data-region="panel">{props.panel}</aside>
          </Window>
        </Show>
      </div>

      <Show when={startOpen()}>
        <div data-ui="start-menu" role="menu" aria-label={t("win.start")}>
          <div data-ui="start-banner" aria-hidden="true">
            Sonora
          </div>
          <ul>
            <For each={startItems}>
              {(item) => (
                <li>
                  <button
                    type="button"
                    role="menuitem"
                    data-ui="start-item"
                    onClick={() => go(item.href)}
                  >
                    <ShellIcon name={item.icon} size={16} />
                    {t(item.key)}
                  </button>
                </li>
              )}
            </For>
            <li aria-hidden="true">
              <hr data-ui="start-separator" />
            </li>
            <li>
              <button
                type="button"
                role="menuitem"
                data-ui="start-item"
                onClick={() => {
                  setStartOpen(false);
                  setShutdown(true);
                }}
              >
                <ShellIcon name="close" size={16} />
                {t("win.shutdown")}
              </button>
            </li>
          </ul>
        </div>
      </Show>

      <Show when={!hasTaskbar()}>
        <div data-region="dock">
          <button
            type="button"
            data-ui="start-button"
            aria-label={t("win.start")}
            aria-expanded={startOpen()}
            aria-haspopup="menu"
            onClick={() => setStartOpen((o) => !o)}
          >
            <ShellIcon name="start" size={32} />
          </button>
          <For each={taskButtons().filter((b) => wm.state.wins[b.id].minimized)}>
            {(b) => (
              <button
                type="button"
                data-ui="dock-icon"
                aria-label={b.title}
                title={b.title}
                onClick={() => wm.focus(b.id)}
              >
                <ShellIcon name={b.icon} size={32} />
              </button>
            )}
          </For>
        </div>
      </Show>

      <footer data-region="taskbar" hidden={!hasTaskbar()}>
        <button
          type="button"
          data-ui="start-button"
          aria-expanded={startOpen()}
          aria-haspopup="menu"
          onClick={() => setStartOpen((o) => !o)}
        >
          <ShellIcon name="start" size={16} />
          {t("win.start")}
        </button>
        <div data-ui="taskbar-windows">
          <For each={taskButtons()}>
            {(b) => (
              <button
                type="button"
                data-ui="taskbar-button"
                aria-pressed={wm.front() === b.id && !wm.state.wins[b.id].minimized}
                onClick={() => wm.taskbarClick(b.id)}
              >
                <ShellIcon name={b.icon} size={16} />
                <span>{b.title}</span>
              </button>
            )}
          </For>
        </div>
        <div data-ui="tray">
          <Volume />
          <Clock />
        </div>
      </footer>

      <div data-region="toasts" aria-live="polite">
        {props.toasts}
      </div>

      <Dynamic
        component={slot("Dialog")}
        title={t("win.shutdownTitle")}
        open={shutdown()}
        onClose={() => setShutdown(false)}
      >
        <p>{t("win.shutdownQuestion")}</p>
        <div data-ui="dialog-actions">
          <Dynamic
            component={slot("Button")}
            variant="primary"
            onClick={() => void getCurrentWindow().close()}
          >
            {t("win.ok")}
          </Dynamic>
          <Dynamic component={slot("Button")} onClick={() => setShutdown(false)}>
            {t("common.cancel")}
          </Dynamic>
        </div>
      </Dynamic>
    </div>
  );
}
