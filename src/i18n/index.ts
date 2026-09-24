// Typed translations. Spanish is bundled; English loads on demand.
import { createSignal } from "solid-js";
import es, { type MessageKey, type Messages } from "./es";

export type Locale = "es" | "en";
export type LanguagePref = Locale | "system";
export type { MessageKey };

const [locale, setLocaleSignal] = createSignal<Locale>("es");
const [messages, setMessages] = createSignal<Messages>(es);
let voice: Partial<Messages> = {};
const [voiceVersion, setVoiceVersion] = createSignal(0);

export { locale };

/** Picks a supported locale from BCP-47 tags (e.g. navigator.languages). */
export function detectLocale(tags: readonly string[]): Locale {
  for (const tag of tags) {
    const base = tag.toLowerCase().split("-")[0];
    if (base === "es" || base === "en") return base;
  }
  return "es";
}

const LANG_STORAGE_KEY = "sonora.lang";

export function storedLanguagePref(): LanguagePref {
  try {
    const v = localStorage.getItem(LANG_STORAGE_KEY);
    return v === "es" || v === "en" ? v : "system";
  } catch {
    return "system";
  }
}

export function storeLanguagePref(pref: LanguagePref) {
  try {
    localStorage.setItem(LANG_STORAGE_KEY, pref);
  } catch {
    // Ignored: settings in SQLite remain the source of truth.
  }
}

export function systemLocale(): Locale {
  return detectLocale(typeof navigator === "undefined" ? [] : navigator.languages);
}

export async function setLanguage(pref: LanguagePref): Promise<void> {
  const next = pref === "system" ? systemLocale() : pref;
  const msgs = next === "en" ? (await import("./en")).default : es;
  setMessages(() => msgs);
  setLocaleSignal(next);
  document.documentElement.lang = next;
}

/** Theme voice overrides (manifest `voice`), applied on top of the locale. */
export function setVoice(overrides: Partial<Messages> | null) {
  voice = overrides ?? {};
  setVoiceVersion((v) => v + 1);
}

/** Translates a key, replacing `{name}` placeholders with params. */
export function t(key: MessageKey, params?: Record<string, string | number>): string {
  voiceVersion();
  const template = voice[key] ?? messages()[key] ?? key;
  if (!params) return template;
  return template.replace(/\{(\w+)\}/g, (m, name: string) =>
    name in params ? String(params[name]) : m,
  );
}
