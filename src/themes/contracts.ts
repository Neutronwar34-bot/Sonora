// Slot contracts: the props every theme component receives for each slot.
// Theme components are presentational: data in, callbacks out. No IPC, no domain state.
import type { Component, JSX } from "solid-js";

export interface ArtistLink {
  id: string | null;
  name: string;
}

/** Track data as rendered by list rows and headers. */
export interface TrackView {
  id: string;
  title: string;
  artists: ArtistLink[];
  album: { id: string | null; title: string } | null;
  durationMs: number | null;
  thumbUrl: string | null;
  explicit: boolean;
  liked: boolean;
  downloaded: boolean;
}

export interface CardView {
  id: string;
  title: string;
  subtitle: string;
  thumbUrl: string | null;
}

export type RepeatMode = "off" | "all" | "one";

interface WithChildren {
  children?: JSX.Element;
}

export interface SlotProps {
  AppFrame: WithChildren;
  NavItem: { href: string; label: string; icon: string; active: boolean };
  PlaylistNavItem: { href: string; name: string; active: boolean; playing: boolean };
  SearchBox: {
    value: string;
    placeholder: string;
    onInput: (value: string) => void;
    onSubmit: (value: string) => void;
  };
  PlayButton: { playing: boolean; disabled?: boolean; onToggle: () => void; label: string };
  TransportControls: {
    playing: boolean;
    canPrevious: boolean;
    canNext: boolean;
    onToggle: () => void;
    onPrevious: () => void;
    onNext: () => void;
  };
  ProgressBar: {
    positionMs: number;
    durationMs: number;
    bufferedMs: number;
    onSeek: (ms: number) => void;
  };
  VolumeControl: {
    volume: number;
    muted: boolean;
    onVolume: (v: number) => void;
    onMute: () => void;
  };
  LikeButton: { liked: boolean; onToggle: () => void };
  ShuffleButton: { active: boolean; onToggle: () => void; smart?: boolean };
  RepeatButton: { mode: RepeatMode; onCycle: () => void };
  TrackRow: {
    track: TrackView;
    index: number;
    playing: boolean;
    selected: boolean;
    onPlay: () => void;
    onSelect: (e: MouseEvent) => void;
    onContextMenu: (e: MouseEvent) => void;
    /** Toggles "liked" (the heart shows `track.liked`). */
    onLike?: () => void;
  };
  TrackListHeader: { columns: string[] };
  CoverArt: { url: string | null; size: number; alt: string };
  AlbumCard: CardView & { onOpen: () => void; onPlay: () => void };
  ArtistCard: CardView & { onOpen: () => void };
  PlaylistCard: CardView & { onOpen: () => void; onPlay: () => void };
  ShelfRow: WithChildren & {
    title: string;
    /** Optional control next to the title (e.g. "Show all"). */
    action?: JSX.Element;
    /** "row" scrolls horizontally (carousels); "grid" wraps (default). */
    layout?: "row" | "grid";
  };
  PageHeader: WithChildren & {
    kind: "album" | "artist" | "playlist";
    /** Stable id of what the page shows (themes may derive a layout from it). */
    id?: string;
    title: string;
    subtitle: string;
    thumbUrl: string | null;
    /** Rich line under the title (e.g. linked artist names). */
    meta?: JSX.Element;
  };
  NowPlaying: WithChildren & { track: TrackView | null };
  /** The mini player window; children are the transport and progress controls. */
  MiniPlayer: WithChildren & { track: TrackView | null; playing: boolean; onToggle: () => void };
  LyricsView: {
    lines: { timeMs: number | null; text: string }[];
    activeIndex: number;
    onSeek: (ms: number) => void;
  };
  QueuePanel: WithChildren & { title: string };
  ContextMenu: {
    x: number;
    y: number;
    items: { id: string; label: string; disabled?: boolean; danger?: boolean }[];
    onSelect: (id: string) => void;
    onClose: () => void;
  };
  Dialog: WithChildren & { title: string; open: boolean; onClose: () => void };
  Toast: { kind: "info" | "success" | "error"; message: string; onDismiss: () => void };
  Tabs: { tabs: { id: string; label: string }[]; active: string; onChange: (id: string) => void };
  Toggle: { checked: boolean; label: string; onChange: (v: boolean) => void };
  Slider: {
    value: number;
    min: number;
    max: number;
    step?: number;
    label: string;
    onChange: (v: number) => void;
  };
  Button: WithChildren & {
    variant?: "primary" | "secondary" | "ghost" | "danger";
    disabled?: boolean;
    onClick: () => void;
  };
  Input: { value: string; label: string; placeholder?: string; onInput: (v: string) => void };
  EmptyState: WithChildren & { title: string; message: string };
  /** Skeleton while something loads: list rows (default) or cards. */
  Loading: { label: string; shape?: "rows" | "cards" };
  EqualizerPanel: {
    bands: number[];
    preamp: number;
    onBand: (i: number, gainDb: number) => void;
    onPreamp: (gainDb: number) => void;
  };
  WrappedCard: WithChildren & { title: string; value: string };
  /** A page's big title. `decorative`: shown but hidden from screen readers
   *  (the page has another heading). */
  PageTitle: { text: string; decorative?: boolean };
  /** Output levels (RMS, 0–1 per channel), only for themes with `wantsLevels`. */
  LevelMeter: { l: number; r: number };
  /** Console shell: the record player (or whatever the theme draws) with the cover. */
  Turntable: {
    coverUrl: string | null;
    /** Changes with every track (animations restart on it). */
    trackId: string | null;
    playing: boolean;
    /** Track progress, 0–1. */
    progress: number;
  };
  /** Console shell: the display with time, volume and what is playing. */
  /** Scene behind the app (windows and classic shells; nothing by default).
   *  `slowed`: playback runs below normal speed (Vaporwave's vapor mode).
   *  `colors`: the playing cover's palette (hex without "#") for `wantsPalette` themes. */
  DesktopBackdrop: { slowed: boolean; coverUrl: string | null; colors: string[] };
  /** Icons of the windows shell (desktop, taskbar, title bars): 16 or 32 px. */
  ShellIcon: { name: string; size: 16 | 32 };
  DeckDisplay: {
    positionMs: number;
    durationMs: number;
    title: string | null;
    artists: string;
    /** 0–100. */
    volume: number;
    playing: boolean;
  };
}

export type SlotName = keyof SlotProps;

export type SlotComponents = { [K in SlotName]: Component<SlotProps[K]> };

export const SLOT_NAMES = [
  "AppFrame",
  "NavItem",
  "PlaylistNavItem",
  "SearchBox",
  "PlayButton",
  "TransportControls",
  "ProgressBar",
  "VolumeControl",
  "LikeButton",
  "ShuffleButton",
  "RepeatButton",
  "TrackRow",
  "TrackListHeader",
  "CoverArt",
  "AlbumCard",
  "ArtistCard",
  "PlaylistCard",
  "ShelfRow",
  "PageHeader",
  "NowPlaying",
  "MiniPlayer",
  "LyricsView",
  "QueuePanel",
  "ContextMenu",
  "Dialog",
  "Toast",
  "Tabs",
  "Toggle",
  "Slider",
  "Button",
  "Input",
  "EmptyState",
  "Loading",
  "EqualizerPanel",
  "WrappedCard",
  "PageTitle",
  "LevelMeter",
  "Turntable",
  "DeckDisplay",
  "ShellIcon",
  "DesktopBackdrop",
] as const satisfies readonly SlotName[];

// Compile-time check that SLOT_NAMES lists every slot.
type Missing = Exclude<SlotName, (typeof SLOT_NAMES)[number]>;
const _allSlotsListed: Missing extends never ? true : Missing = true;
void _allSlotsListed;
