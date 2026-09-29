// UI-only state: panels, context menu and toasts. No domain data lives here.
import { createSignal } from "solid-js";
import { createStore, produce } from "solid-js/store";

export type RightPanel = "queue" | "lyrics" | "equalizer" | null;

const [rightPanel, setRightPanel] = createSignal<RightPanel>(null);

export { rightPanel };

/** Closes the right panel (the bottom sheet on phones). */
export function closePanel() {
  setRightPanel(null);
}

export function togglePanel(panel: Exclude<RightPanel, null>) {
  setRightPanel((p) => (p === panel ? null : panel));
}

/** The smart playlist editor: closed, new (`{}`), or editing a playlist. */
export interface SmartEditorState {
  playlistId?: string;
  initial?: import("../ipc").SmartRules;
}

const [smartEditor, setSmartEditor] = createSignal<SmartEditorState | null>(null);

export { smartEditor };

export function openSmartEditor(state: SmartEditorState = {}) {
  setSmartEditor(state);
}

export function closeSmartEditor() {
  setSmartEditor(null);
}

/** Playlist tool dialog (duplicates or merge) for one playlist. */
export type PlaylistToolState =
  | { kind: "duplicates" | "merge"; playlist: import("../ipc").PlaylistInfo }
  | { kind: "import"; report: import("../ipc").ImportReport };

const [playlistTool, setPlaylistTool] = createSignal<PlaylistToolState | null>(null);

export { playlistTool };

export function openPlaylistTool(state: PlaylistToolState) {
  setPlaylistTool(state);
}

export function closePlaylistTool() {
  setPlaylistTool(null);
}

const [paletteOpen, setPaletteOpen] = createSignal(false);

export { paletteOpen };

export function togglePalette() {
  setPaletteOpen((o) => !o);
}

export function closePalette() {
  setPaletteOpen(false);
}

export interface MenuItem {
  id: string;
  label: string;
  disabled?: boolean;
  danger?: boolean;
  run: () => void;
}

export interface ContextMenuState {
  x: number;
  y: number;
  items: MenuItem[];
}

const [contextMenu, setContextMenu] = createSignal<ContextMenuState | null>(null);

export { contextMenu };

export function openContextMenu(e: MouseEvent | { x: number; y: number }, items: MenuItem[]) {
  if ("preventDefault" in e) e.preventDefault();
  const x = "clientX" in e ? e.clientX : e.x;
  const y = "clientY" in e ? e.clientY : e.y;
  setContextMenu({ x, y, items });
}

export function closeContextMenu() {
  setContextMenu(null);
}

export interface Toast {
  id: number;
  kind: "info" | "success" | "error";
  message: string;
}

const [toasts, setToasts] = createStore<{ list: Toast[] }>({ list: [] });

export { toasts };

let nextToast = 1;

export function showToast(message: string, kind: Toast["kind"] = "info", ms = 3500) {
  const id = nextToast++;
  setToasts(produce((s) => s.list.push({ id, kind, message })));
  if (ms > 0) setTimeout(() => dismissToast(id), ms);
}

export function dismissToast(id: number) {
  setToasts("list", (l) => l.filter((t) => t.id !== id));
}
