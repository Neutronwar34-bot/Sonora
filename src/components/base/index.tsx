// Base slot implementations (see src/themes/contracts.ts). They only use theme
// tokens, so a theme that defines tokens alone is fully functional.
import { createEffect, createSignal, For, on, onCleanup, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../../i18n";
import { EQ_FREQUENCIES } from "../../lib/eqPresets";
import { artistNames, formatDuration } from "../../lib/format";
import { blurUrl, imgUrl } from "../../lib/images";
// Used at render time only (the registry imports this module too).
import { openContextMenu } from "../../stores/ui";
import type { SlotComponents, SlotProps } from "../../themes/contracts";
import { slot } from "../../themes/registry";
import { Icon, type IconName, isIconName } from "../Icon";
import "./base.css";

function PlayButton(p: SlotProps["PlayButton"]) {
  return (
    <button
      type="button"
      data-ui="play-button"
      class="round"
      disabled={p.disabled}
      aria-label={p.label}
      onClick={p.onToggle}
    >
      <Icon name={p.playing ? "pause" : "play"} size={22} />
    </button>
  );
}

function TransportControls(p: SlotProps["TransportControls"]) {
  return (
    <div data-ui="transport">
      <button
        type="button"
        data-ui="icon-button"
        disabled={!p.canPrevious}
        aria-label={t("player.previous")}
        onClick={p.onPrevious}
      >
        <Icon name="previous" />
      </button>
      <Dynamic
        component={slot("PlayButton")}
        playing={p.playing}
        label={p.playing ? t("player.pause") : t("player.play")}
        onToggle={p.onToggle}
      />
      <button
        type="button"
        data-ui="icon-button"
        disabled={!p.canNext}
        aria-label={t("player.next")}
        onClick={p.onNext}
      >
        <Icon name="next" />
      </button>
    </div>
  );
}

function ProgressBar(p: SlotProps["ProgressBar"]) {
  // While dragging, show the thumb position without seeking on every step.
  const [drag, setDrag] = createSignal<number | null>(null);
  const value = () => drag() ?? p.positionMs;
  return (
    <div data-ui="progress">
      <span data-ui="time">{formatDuration(value())}</span>
      <input
        type="range"
        min={0}
        max={Math.max(1, p.durationMs)}
        step={1000}
        value={value()}
        aria-label={t("player.seek")}
        aria-valuetext={`${formatDuration(value())} / ${formatDuration(p.durationMs)}`}
        style={{ "--fill": `${(value() / Math.max(1, p.durationMs)) * 100}%` }}
        onInput={(e) => setDrag(Number(e.currentTarget.value))}
        onChange={(e) => {
          p.onSeek(Number(e.currentTarget.value));
          setDrag(null);
        }}
      />
      <span data-ui="time">{formatDuration(p.durationMs)}</span>
    </div>
  );
}

function VolumeControl(p: SlotProps["VolumeControl"]) {
  return (
    <div data-ui="volume">
      <button
        type="button"
        data-ui="icon-button"
        aria-label={p.muted ? t("player.unmute") : t("player.mute")}
        onClick={p.onMute}
      >
        <Icon name={p.muted || p.volume === 0 ? "mute" : "volume"} />
      </button>
      <input
        type="range"
        min={0}
        max={100}
        value={p.muted ? 0 : Math.round(p.volume * 100)}
        aria-label={t("player.volume")}
        style={{ "--fill": `${p.muted ? 0 : p.volume * 100}%` }}
        onInput={(e) => p.onVolume(Number(e.currentTarget.value) / 100)}
      />
    </div>
  );
}

function ShuffleButton(p: SlotProps["ShuffleButton"]) {
  return (
    <button
      type="button"
      data-ui="icon-button"
      aria-pressed={p.active}
      aria-label={t(p.smart ? "player.smartShuffle" : "player.shuffle")}
      title={t(p.smart ? "player.smartShuffle" : "player.shuffle")}
      data-smart={p.smart || undefined}
      onClick={p.onToggle}
    >
      <Icon name="shuffle" />
      <Show when={p.smart}>
        <span data-ui="smart-mark" aria-hidden="true">
          ✦
        </span>
      </Show>
    </button>
  );
}

function RepeatButton(p: SlotProps["RepeatButton"]) {
  const label = () =>
    t(
      p.mode === "one"
        ? "player.repeatOne"
        : p.mode === "all"
          ? "player.repeatAll"
          : "player.repeatOff",
    );
  return (
    <button
      type="button"
      data-ui="icon-button"
      data-mode={p.mode}
      aria-pressed={p.mode !== "off"}
      aria-label={label()}
      onClick={p.onCycle}
    >
      <Icon name="repeat" />
      <Show when={p.mode === "one"}>
        <span data-ui="badge">1</span>
      </Show>
    </button>
  );
}

function LikeButton(p: SlotProps["LikeButton"]) {
  return (
    <button
      type="button"
      data-ui="icon-button"
      aria-pressed={p.liked}
      aria-label={t("player.like")}
      onClick={p.onToggle}
    >
      <Icon name="heart" filled={p.liked} />
    </button>
  );
}

function CoverArt(p: SlotProps["CoverArt"]) {
  // When the picture changes (next song), the old one stays until the new
  // one is ready: no blank flash while it downloads. The first one shows at
  // once (lists don't wait), fading in when it arrives.
  const [src, setSrc] = createSignal(imgUrl(p.url, p.size));
  const [loaded, setLoaded] = createSignal(false);
  createEffect(
    on(
      () => imgUrl(p.url, p.size),
      (next, prev) => {
        if (prev === undefined || !next || !src()) {
          setSrc(next);
          return;
        }
        const img = new Image();
        img.decoding = "async";
        img.onload = img.onerror = () => {
          if (imgUrl(p.url, p.size) === next) setSrc(next);
        };
        img.src = next;
      },
      { defer: true },
    ),
  );
  return (
    <Show
      when={src()}
      fallback={
        // A size hint, not inline width/height: cards and grids size covers
        // in CSS, and a fixed placeholder looked bigger than its neighbors.
        <div data-ui="cover" data-empty style={{ "--cover-size": `${p.size}px` }} />
      }
    >
      {(url) => (
        <img
          data-ui="cover"
          data-fade
          data-loaded={loaded() || undefined}
          src={url()}
          alt={p.alt}
          width={p.size}
          height={p.size}
          loading="lazy"
          decoding="async"
          onLoad={() => setLoaded(true)}
          onError={() => setLoaded(true)}
        />
      )}
    </Show>
  );
}

function TrackRow(p: SlotProps["TrackRow"]) {
  // Presentational: selection, keyboard and pointer events live on the list's
  // row wrapper, so every theme gets the same accessible behavior.
  return (
    <div
      data-ui="track-row"
      data-selected={p.selected || undefined}
      data-playing={p.playing || undefined}
    >
      <span data-ui="cell-index">
        <Show
          when={p.playing}
          fallback={
            <>
              <span data-ui="row-number">{p.index + 1}</span>
              <span data-ui="row-play" aria-hidden="true">
                <Icon name="play" size={16} />
              </span>
            </>
          }
        >
          <span data-ui="eq" role="img" aria-label={t("list.nowPlaying")}>
            <i />
            <i />
            <i />
          </span>
        </Show>
      </span>
      <span data-ui="cell-title">
        <Dynamic component={slot("CoverArt")} url={p.track.thumbUrl} size={40} alt="" />
        <span data-ui="title-stack">
          <span data-ui="track-title">{p.track.title}</span>
          <span data-ui="track-artists">
            <Show when={p.track.explicit}>
              <span data-ui="explicit" title={t("list.explicit")}>
                E
              </span>
            </Show>
            {artistNames(p.track)}
          </span>
        </span>
      </span>
      <span data-ui="cell-album">{p.track.album?.title ?? ""}</span>
      <span data-ui="cell-duration">
        <Show when={p.onLike}>
          {(like) => (
            // The row wrapper owns click/dblclick: keep the heart from selecting or playing.
            // biome-ignore lint/a11y/noStaticElementInteractions: only stops propagation; the button inside is the control
            // biome-ignore lint/a11y/useKeyWithClickEvents: same as above
            <span
              data-ui="row-like"
              data-liked={p.track.liked || undefined}
              onClick={(e) => e.stopPropagation()}
              onDblClick={(e) => e.stopPropagation()}
            >
              <LikeButton liked={p.track.liked} onToggle={like()} />
            </span>
          )}
        </Show>
        <Show when={p.track.downloaded}>
          <span data-ui="downloaded-badge" title={t("list.downloaded")}>
            <Icon name="download" size={14} title={t("list.downloaded")} />
          </span>
        </Show>
        <span>{p.track.durationMs != null ? formatDuration(p.track.durationMs) : ""}</span>
      </span>
    </div>
  );
}

function TrackListHeader(p: SlotProps["TrackListHeader"]) {
  return (
    <div data-ui="track-header" aria-hidden="true">
      <For each={p.columns}>{(c) => <span>{c}</span>}</For>
    </div>
  );
}

function Card(p: {
  id?: string;
  title: string;
  subtitle: string;
  thumbUrl: string | null;
  round?: boolean;
  onOpen: () => void;
  onPlay?: () => void;
}) {
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: a right-click shortcut; open and play are the card's own buttons
    <div
      data-ui="card"
      data-liked={p.id === "liked" || undefined}
      data-round={p.round || undefined}
      onContextMenu={(e) =>
        openContextMenu(e, [
          ...(p.onPlay ? [{ id: "play", label: t("player.play"), run: () => p.onPlay?.() }] : []),
          { id: "open", label: t("menu.open"), run: () => p.onOpen() },
        ])
      }
    >
      <button type="button" data-ui="card-open" onClick={p.onOpen}>
        <Dynamic component={slot("CoverArt")} url={p.thumbUrl} size={160} alt="" />
        <span data-ui="card-title">{p.title}</span>
        <span data-ui="card-subtitle">{p.subtitle}</span>
      </button>
      <Show when={p.onPlay}>
        {(play) => (
          <button
            type="button"
            data-ui="card-play"
            class="round"
            aria-label={t("player.play")}
            onClick={() => play()()}
          >
            <Icon name="play" />
          </button>
        )}
      </Show>
    </div>
  );
}

const AlbumCard = (p: SlotProps["AlbumCard"]) => <Card {...p} />;
const PlaylistCard = (p: SlotProps["PlaylistCard"]) => <Card {...p} />;
const ArtistCard = (p: SlotProps["ArtistCard"]) => <Card {...p} round />;

function ShelfRow(p: SlotProps["ShelfRow"]) {
  return (
    <section data-ui="shelf">
      <div data-ui="shelf-header">
        <h2 data-ui="shelf-title">{p.title}</h2>
        {p.action}
      </div>
      <div data-ui="shelf-items" data-layout={p.layout ?? "grid"}>
        {p.children}
      </div>
    </section>
  );
}

function PageHeader(p: SlotProps["PageHeader"]) {
  return (
    <header data-ui="page-header" data-kind={p.kind}>
      {/* Color field from the pre-blurred cover (themes that want it show it). */}
      <Show when={blurUrl(p.thumbUrl)}>
        {(bg) => (
          <div data-ui="page-field" aria-hidden="true">
            <img
              src={bg()}
              alt=""
              decoding="async"
              onLoad={(e) => e.currentTarget.classList.add("ready")}
            />
          </div>
        )}
      </Show>
      <div data-ui="page-cover" data-round={p.kind === "artist" || undefined}>
        <Dynamic
          component={slot("CoverArt")}
          url={p.thumbUrl}
          size={p.kind === "artist" ? 320 : 256}
          alt=""
        />
      </div>
      <div data-ui="page-info">
        <Dynamic component={slot("PageTitle")} text={p.title} />
        <Show when={p.meta}>
          <p data-ui="page-meta">{p.meta}</p>
        </Show>
        <p data-ui="page-subtitle">{p.subtitle}</p>
        <div data-ui="page-actions">{p.children}</div>
      </div>
    </header>
  );
}

function PageTitle(p: SlotProps["PageTitle"]) {
  return (
    <Show when={p.decorative} fallback={<h1 data-ui="page-title">{p.text}</h1>}>
      <p data-ui="page-title" aria-hidden="true">
        {p.text}
      </p>
    </Show>
  );
}

function LevelMeter(p: SlotProps["LevelMeter"]) {
  // dB scale (−48..0) so quiet passages still move.
  const pct = (v: number) =>
    Math.min(100, Math.max(0, ((20 * Math.log10(Math.max(v, 1e-6)) + 48) / 48) * 100));
  return (
    <div data-ui="level-meter" aria-hidden="true">
      <span style={{ "--level": `${pct(p.l)}%` }} />
      <span style={{ "--level": `${pct(p.r)}%` }} />
    </div>
  );
}

function Turntable(p: SlotProps["Turntable"]) {
  return (
    <div data-ui="turntable" data-playing={p.playing || undefined}>
      <Dynamic component={slot("CoverArt")} url={p.coverUrl} size={240} alt="" />
    </div>
  );
}

function DeckDisplay(p: SlotProps["DeckDisplay"]) {
  return (
    <div data-ui="deck-display">
      <span data-ui="deck-time">
        {formatDuration(p.positionMs)} / {formatDuration(p.durationMs)}
      </span>
      <span data-ui="deck-title">{p.title ?? t("player.nothing")}</span>
      <span data-ui="deck-artists">{p.artists}</span>
    </div>
  );
}

function ShellIcon(p: SlotProps["ShellIcon"]) {
  // "start" (the Start button) has no icon of its own in the base set.
  const name = (): IconName => (isIconName(p.name) ? p.name : "nowPlaying");
  return <Icon name={name()} size={p.size === 32 ? 28 : 16} />;
}

function DesktopBackdrop(_p: SlotProps["DesktopBackdrop"]) {
  return null;
}

function Dialog(p: SlotProps["Dialog"]) {
  let ref: HTMLDialogElement | undefined;
  createEffect(() => {
    if (!ref) return;
    if (p.open && !ref.open) ref.showModal();
    if (!p.open && ref.open) ref.close();
  });
  return (
    // Escape is handled by the native `cancel` event; the click only catches the backdrop.
    // biome-ignore lint/a11y/useKeyWithClickEvents: see above
    <dialog
      ref={ref}
      data-ui="dialog"
      aria-label={p.title}
      onCancel={(e) => {
        e.preventDefault();
        p.onClose();
      }}
      onClick={(e) => {
        // A click on the backdrop lands on the <dialog> itself.
        if (e.target === ref) p.onClose();
      }}
    >
      <div data-ui="dialog-body">
        <h2 data-ui="dialog-title">{p.title}</h2>
        {p.children}
      </div>
    </dialog>
  );
}

function Input(p: SlotProps["Input"]) {
  return (
    <label data-ui="field">
      <span data-ui="field-label">{p.label}</span>
      <input
        data-ui="input"
        type="text"
        value={p.value}
        placeholder={p.placeholder}
        onInput={(e) => p.onInput(e.currentTarget.value)}
      />
    </label>
  );
}

function ContextMenu(p: SlotProps["ContextMenu"]) {
  let ref: HTMLDivElement | undefined;
  const [pos, setPos] = createSignal({ x: p.x, y: p.y });
  onMount(() => {
    // Keep the menu inside the window and focus its first item.
    if (!ref) return;
    const r = ref.getBoundingClientRect();
    setPos({
      x: Math.min(p.x, window.innerWidth - r.width - 8),
      y: Math.min(p.y, window.innerHeight - r.height - 8),
    });
    ref.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") p.onClose();
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const items = [
          ...(ref?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? []),
        ];
        const i = items.indexOf(document.activeElement as HTMLButtonElement);
        const next = items[(i + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length];
        next?.focus();
      }
    };
    const onDown = (e: PointerEvent) => {
      if (ref && !ref.contains(e.target as Node)) p.onClose();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("pointerdown", onDown, true);
    window.addEventListener("blur", p.onClose);
    onCleanup(() => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("blur", p.onClose);
    });
  });
  return (
    <div
      ref={ref}
      data-ui="context-menu"
      role="menu"
      // On phones the menu is a bottom sheet (mobile.css): no pointer position.
      style={
        document.documentElement.hasAttribute("data-mobile")
          ? undefined
          : { left: `${pos().x}px`, top: `${pos().y}px` }
      }
    >
      <For each={p.items}>
        {(item) => (
          <button
            type="button"
            role="menuitem"
            disabled={item.disabled}
            data-danger={item.danger || undefined}
            onClick={() => {
              p.onSelect(item.id);
              p.onClose();
            }}
          >
            {item.label}
          </button>
        )}
      </For>
    </div>
  );
}

function Tabs(p: SlotProps["Tabs"]) {
  return (
    <div data-ui="tabs" role="tablist">
      <For each={p.tabs}>
        {(tab) => (
          <button
            type="button"
            role="tab"
            aria-selected={tab.id === p.active}
            tabIndex={tab.id === p.active ? 0 : -1}
            onClick={() => p.onChange(tab.id)}
          >
            {tab.label}
          </button>
        )}
      </For>
    </div>
  );
}

function EmptyState(p: SlotProps["EmptyState"]) {
  return (
    <div data-ui="empty-state">
      <h2>{p.title}</h2>
      <p>{p.message}</p>
      {p.children}
    </div>
  );
}

function WrappedCard(p: SlotProps["WrappedCard"]) {
  return (
    <article data-ui="wrapped-card">
      <h2 data-ui="wrapped-title">{p.title}</h2>
      <p data-ui="wrapped-value">{p.value}</p>
      {p.children}
    </article>
  );
}

function LyricsView(p: SlotProps["LyricsView"]) {
  let list!: HTMLOListElement;
  // Wheel or touch scrolling pauses following the song for a few seconds.
  let manualUntil = 0;
  const hold = () => {
    manualUntil = performance.now() + 4000;
  };
  createEffect(
    on(
      () => p.lines,
      () => list.scrollTo({ top: 0 }),
      { defer: true },
    ),
  );
  createEffect(
    on(
      () => p.activeIndex,
      (i) => {
        if (i < 0 || performance.now() < manualUntil) return;
        const el = list.children[i] as HTMLElement | undefined;
        if (!el) return;
        const reduce = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
        list.scrollTo({
          top: el.offsetTop - list.clientHeight / 2 + el.offsetHeight / 2,
          behavior: reduce ? "auto" : "smooth",
        });
      },
    ),
  );
  const synced = () => p.lines.some((l) => l.timeMs != null);
  return (
    <ol
      data-ui="lyrics"
      data-synced={synced() || undefined}
      ref={list}
      onWheel={hold}
      onTouchMove={hold}
    >
      <For each={p.lines}>
        {(line, i) => (
          <li
            data-ui="lyric-line"
            data-state={i() === p.activeIndex ? "active" : i() < p.activeIndex ? "past" : undefined}
            aria-current={i() === p.activeIndex ? "true" : undefined}
          >
            <Show when={line.timeMs != null} fallback={line.text || "\u00a0"}>
              <button type="button" onClick={() => p.onSeek(line.timeMs ?? 0)}>
                {line.text || "♪"}
              </button>
            </Show>
          </li>
        )}
      </For>
    </ol>
  );
}

function MiniPlayer(p: SlotProps["MiniPlayer"]) {
  return (
    <div data-ui="mini-player" data-tauri-drag-region>
      <Dynamic
        component={slot("CoverArt")}
        url={p.track?.thumbUrl ?? null}
        size={96}
        alt={p.track?.title ?? ""}
      />
      <div data-ui="mini-body" data-tauri-drag-region>
        <div data-ui="mini-info" data-tauri-drag-region>
          <span data-ui="track-title">{p.track?.title ?? t("player.nothing")}</span>
          <span data-ui="track-artists">
            {p.track ? p.track.artists.map((a) => a.name).join(", ") : ""}
          </span>
        </div>
        {p.children}
      </div>
    </div>
  );
}

/** "Ghosts" of what is coming (T5.32): rows or cards that shimmer. */
function Loading(p: SlotProps["Loading"]) {
  const cards = () => p.shape === "cards";
  return (
    <div data-ui="loading" data-shape={cards() ? "cards" : "rows"} role="status" aria-live="polite">
      <span class="visually-hidden">{p.label}</span>
      <For each={Array.from({ length: cards() ? 6 : 7 }, (_, i) => i)}>
        {(i) => (
          <div data-ui="skeleton-item" aria-hidden="true" style={{ "--i": i }}>
            <span data-ui="skeleton-block" data-part="cover" />
            <span data-ui="skeleton-lines">
              <span data-ui="skeleton-block" data-part="title" />
              <span data-ui="skeleton-block" data-part="sub" />
            </span>
          </div>
        )}
      </For>
    </div>
  );
}

function Toast(p: SlotProps["Toast"]) {
  return (
    <div data-ui="toast" data-kind={p.kind} role={p.kind === "error" ? "alert" : "status"}>
      <span>{p.message}</span>
      <button
        type="button"
        data-ui="icon-button"
        aria-label={t("common.close")}
        onClick={p.onDismiss}
      >
        <Icon name="close" size={16} />
      </button>
    </div>
  );
}

function EqualizerPanel(p: SlotProps["EqualizerPanel"]) {
  // `value` is an accessor so sliders follow preset changes.
  const slider = (label: string, value: () => number, onChange: (v: number) => void) => (
    <label data-ui="eq-band">
      <span data-ui="eq-value">
        {value() > 0 ? "+" : ""}
        {value()}
      </span>
      <span data-ui="eq-track">
        <input
          type="range"
          min={-12}
          max={12}
          step={1}
          value={value()}
          aria-label={`${label} (dB)`}
          aria-orientation="vertical"
          aria-valuetext={`${value()} dB`}
          onInput={(e) => onChange(Number(e.currentTarget.value))}
        />
      </span>
      <span data-ui="eq-freq">{label}</span>
    </label>
  );
  return (
    <div data-ui="eq-bands">
      {slider(t("eq.preamp"), () => p.preamp, p.onPreamp)}
      <span data-ui="eq-divider" aria-hidden="true" />
      <For each={EQ_FREQUENCIES}>
        {(f, i) =>
          slider(
            f,
            () => p.bands[i()] ?? 0,
            (v) => p.onBand(i(), v),
          )
        }
      </For>
    </div>
  );
}

function Button(p: SlotProps["Button"]) {
  return (
    <button
      type="button"
      data-ui="button"
      data-variant={p.variant ?? "secondary"}
      disabled={p.disabled}
      onClick={p.onClick}
    >
      {p.children}
    </button>
  );
}

export const baseSlots: Partial<SlotComponents> = {
  PlayButton,
  TransportControls,
  ProgressBar,
  VolumeControl,
  ShuffleButton,
  RepeatButton,
  LikeButton,
  CoverArt,
  TrackRow,
  TrackListHeader,
  AlbumCard,
  ArtistCard,
  PlaylistCard,
  ShelfRow,
  PageHeader,
  Dialog,
  Input,
  EqualizerPanel,
  LyricsView,
  MiniPlayer,
  PageTitle,
  LevelMeter,
  Turntable,
  DeckDisplay,
  ShellIcon,
  DesktopBackdrop,
  ContextMenu,
  Tabs,
  EmptyState,
  WrappedCard,
  Loading,
  Toast,
  Button,
};
