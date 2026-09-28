import type { MessageKey } from "../i18n";
import type { SlotComponents } from "./contracts";

export type ShellId = "classic" | "console" | "editorial" | "windows";
export type Motion = "none" | "subtle" | "snappy" | "playful" | "slow";
export type Effects = "none" | "light" | "heavy";
export type ColorScheme = "light" | "dark" | "both";

export interface LocalizedName {
  es: string;
  en: string;
}

export interface ThemeManifest {
  id: string;
  name: LocalizedName;
  /** One-line pitch shown in the theme picker. */
  tagline: LocalizedName;
  shell: ShellId;
  shellOptions: Record<string, string | number | boolean>;
  colorScheme: ColorScheme;
  /** Loads the theme's @fontsource packages. Only this theme imports them. */
  fonts?: () => Promise<unknown>;
  /** Row height in lists (px); must match `--row-height`. */
  rowHeight: number;
  motion: Motion;
  effects: Effects;
  wantsLevels: boolean;
  wantsPalette: boolean;
  /** Slot overrides; missing slots fall back to the base components. */
  components?: () => Promise<{ default: Partial<SlotComponents> }>;
  /** Optional i18n overrides with the theme's voice, per interface language. */
  voice: Partial<Record<"es" | "en", Partial<Record<MessageKey, string>>>> | null;
  /** Color variants the user can pick (settings `theme_variant`); "auto" follows
   *  the system. Applied as `data-scheme` on <html>. */
  variants?: { id: string; name: LocalizedName }[];
  /** Extra player features the theme turns on (`vaporMode`: a 0.80× slowed switch). */
  features?: "vaporMode"[];
  /** Colors for the theme picker preview. */
  preview?: { bg: string; fg: string; accent: string };
}

/** Tokens every theme must define (see docs/specs/theme-engine.md). */
export const REQUIRED_TOKENS = [
  "--bg",
  "--bg-elevated",
  "--bg-sunken",
  "--fg",
  "--fg-muted",
  "--fg-subtle",
  "--accent",
  "--accent-fg",
  "--danger",
  "--success",
  "--border",
  "--focus-ring",
  "--font-display",
  "--font-body",
  "--font-mono",
  "--radius-sm",
  "--radius-md",
  "--radius-lg",
  "--space-unit",
  "--row-height",
  "--duration-fast",
  "--duration-base",
  "--easing",
] as const;
