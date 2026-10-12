// Theme registry: themes are loaded on demand with dynamic import(); only the
// active theme's CSS lives in the DOM.
import { type Component, createSignal } from "solid-js";
import { baseSlots } from "../components/base";
import type { SlotComponents, SlotName } from "./contracts";
import type { ThemeManifest } from "./types";

interface ThemeModule {
  manifest: () => Promise<{ default: ThemeManifest }>;
  tokens: () => Promise<{ default: string }>;
  skin: () => Promise<{ default: string }>;
}

/** Every registered theme. Add new themes here (see docs/themes/README.md). */
export const THEMES: Record<string, ThemeModule> = {
  neo: {
    manifest: () => import("./neo/manifest"),
    tokens: () => import("./neo/tokens.css?inline"),
    skin: () => import("./neo/skin.css?inline"),
  },
  brutal: {
    manifest: () => import("./brutal/manifest"),
    tokens: () => import("./brutal/tokens.css?inline"),
    skin: () => import("./brutal/skin.css?inline"),
  },
  punk: {
    manifest: () => import("./punk/manifest"),
    tokens: () => import("./punk/tokens.css?inline"),
    skin: () => import("./punk/skin.css?inline"),
  },
  ma: {
    manifest: () => import("./ma/manifest"),
    tokens: () => import("./ma/tokens.css?inline"),
    skin: () => import("./ma/skin.css?inline"),
  },
  terminal: {
    manifest: () => import("./terminal/manifest"),
    tokens: () => import("./terminal/tokens.css?inline"),
    skin: () => import("./terminal/skin.css?inline"),
  },
  hifi: {
    manifest: () => import("./hifi/manifest"),
    tokens: () => import("./hifi/tokens.css?inline"),
    skin: () => import("./hifi/skin.css?inline"),
  },
  swiss: {
    manifest: () => import("./swiss/manifest"),
    tokens: () => import("./swiss/tokens.css?inline"),
    skin: () => import("./swiss/skin.css?inline"),
  },
  win95: {
    manifest: () => import("./win95/manifest"),
    tokens: () => import("./win95/tokens.css?inline"),
    skin: () => import("./win95/skin.css?inline"),
  },
  vapor: {
    manifest: () => import("./vapor/manifest"),
    tokens: () => import("./vapor/tokens.css?inline"),
    skin: () => import("./vapor/skin.css?inline"),
  },
  aurora: {
    manifest: () => import("./aurora/manifest"),
    tokens: () => import("./aurora/tokens.css?inline"),
    skin: () => import("./aurora/skin.css?inline"),
  },
  verde: {
    manifest: () => import("./verde/manifest"),
    tokens: () => import("./verde/tokens.css?inline"),
    skin: () => import("./verde/skin.css?inline"),
  },
};

export const DEFAULT_THEME = "neo";
export const THEME_STORAGE_KEY = "sonora.theme";

export interface LoadedTheme {
  manifest: ThemeManifest;
  slots: Partial<SlotComponents>;
}

const [active, setActive] = createSignal<LoadedTheme | null>(null);
export const activeTheme = active;

/** Renders nothing: used for slots that neither the theme nor the base implement yet. */
const Missing: Component<Record<string, never>> = () => null;

/** Returns the active theme's component for a slot, falling back to the base one. */
export function slot<K extends SlotName>(name: K): SlotComponents[K] {
  return (active()?.slots[name] ?? baseSlots[name] ?? Missing) as SlotComponents[K];
}

export function isThemeId(id: string | null | undefined): id is string {
  return !!id && Object.hasOwn(THEMES, id);
}

function readStoredTheme(): string | null {
  try {
    return localStorage.getItem(THEME_STORAGE_KEY);
  } catch {
    return null;
  }
}

function storeTheme(id: string) {
  try {
    localStorage.setItem(THEME_STORAGE_KEY, id);
  } catch {
    // Storage may be unavailable; the theme still comes from settings on next start.
  }
}

export function initialThemeId(): string {
  const stored = readStoredTheme();
  return isThemeId(stored) ? stored : DEFAULT_THEME;
}

function injectCss(id: string, tokens: string, skin: string): HTMLStyleElement {
  const style = document.createElement("style");
  style.dataset.themeCss = id;
  style.textContent = `${tokens}\n${skin}`;
  document.head.append(style);
  return style;
}

/**
 * Loads a theme and applies it in a single update. Returns the time taken in ms
 * (budget: 250 ms, see docs/03-rendimiento.md).
 */
export async function applyTheme(requested: string): Promise<number> {
  const started = performance.now();
  const id = isThemeId(requested) ? requested : DEFAULT_THEME;
  const mod = THEMES[id];
  if (!mod) throw new Error(`theme not registered: ${id}`);

  const [manifest, tokens, skin] = await Promise.all([mod.manifest(), mod.tokens(), mod.skin()]);
  const loaded = manifest.default;
  const [slots] = await Promise.all([
    loaded.components ? loaded.components().then((m) => m.default) : Promise.resolve({}),
    loaded.fonts ? loaded.fonts() : Promise.resolve(),
  ]);

  const swap = () => {
    const previous = document.head.querySelectorAll("style[data-theme-css]");
    injectCss(id, tokens.default, skin.default);
    document.documentElement.dataset.theme = id;
    for (const el of previous) el.remove();
    setActive({ manifest: loaded, slots });
  };

  const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
  if (active() && !reduced && document.startViewTransition) {
    await document.startViewTransition(swap).updateCallbackDone;
  } else {
    swap();
  }
  storeTheme(id);
  return performance.now() - started;
}
