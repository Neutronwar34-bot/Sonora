// Sonora's DJ (T5.8): the current set, what the DJ says, and its voice.
// Rust picks the songs and writes the lines; this store plays the set,
// follows the playing song and says each line when its song starts.
import { createEffect, createRoot, createSignal, on } from "solid-js";
import { addToQueue, playTracks } from "../hooks/trackActions";
import { t } from "../i18n";
import { type DjSet, ipc } from "../ipc";
import { isAndroid } from "../lib/platform";
import { player } from "./player";
import { settings } from "./settings";
import { showToast } from "./ui";

export interface DjMessage {
  from: "dj" | "me";
  text: string;
}

const [set, setSet] = createSignal<DjSet | null>(null);
const [messages, setMessages] = createSignal<DjMessage[]>([]);
const [busy, setBusy] = createSignal(false);
const VOICE_KEY = "sonora.dj.voice";
const [voice, setVoiceSignal] = createSignal(readVoice());

export { busy, messages, set, voice };

function readVoice(): boolean {
  try {
    return localStorage.getItem(VOICE_KEY) !== "off";
  } catch {
    return true;
  }
}

export function setVoice(on: boolean) {
  setVoiceSignal(on);
  try {
    localStorage.setItem(VOICE_KEY, on ? "on" : "off");
  } catch {
    // Private storage unavailable: the choice lasts this session.
  }
  if (!on) window.speechSynthesis?.cancel();
}

/** Whether the DJ can speak: the Windows WebView can; on Android the
 *  system's text to speech speaks for it. */
export const canSpeak = () =>
  isAndroid || (typeof window !== "undefined" && "speechSynthesis" in window);

/** The music goes down while the DJ talks (like a radio host), and back up. */
let ducked: number | null = null;
function duck(on: boolean) {
  if (on && ducked === null) {
    const v = settings.value?.playback.volume ?? 1;
    ducked = v;
    void ipc.playerSetVolume(Math.max(0.05, v * 0.3));
  } else if (!on && ducked !== null) {
    const v = ducked;
    ducked = null;
    void ipc.playerSetVolume(v);
  }
}

function say(text: string) {
  setMessages((m) => [...m, { from: "dj", text }]);
  if (!voice() || !canSpeak()) return;
  const lang = document.documentElement.lang || "es";
  if (isAndroid) {
    // No "end" event from Android: the music comes back after about the
    // time the line takes to say.
    duck(true);
    void ipc.djSpeak(text, !lang.startsWith("en")).catch(() => undefined);
    setTimeout(() => duck(false), 1200 + text.length * 65);
    return;
  }
  const u = new SpeechSynthesisUtterance(text);
  u.lang = lang.startsWith("en") ? "en-US" : "es-ES";
  u.rate = 1.02;
  u.onstart = () => duck(true);
  u.onend = () => duck(false);
  u.onerror = () => duck(false);
  window.speechSynthesis.cancel();
  window.speechSynthesis.speak(u);
}

/** What the listener asked last (the endless session keeps that vibe). */
let lastAsk = "";
let extending = false;

/** The queue names the session ("DJ · Rock de los 2000"). */
function context(s: DjSet) {
  return { kind: "radio" as const, seed: `DJ · ${s.title}` };
}

/** A different vibe from the current one ("switch it up"). */
export function switchUp() {
  const keys = [
    "dj.try.chill",
    "dj.try.party",
    "dj.try.new",
    "dj.try.favorites",
    "dj.try.decade",
  ] as const;
  const options = keys.map((k) => t(k)).filter((x) => x !== lastAsk);
  void ask(options[Math.floor(Math.random() * options.length)] ?? "");
}

/** Two songs before the end, the next set (same vibe) goes after it: the
 *  DJ never runs out, like Spotify's. */
async function extend(s: DjSet) {
  if (extending) return;
  extending = true;
  try {
    const now = new Date();
    const more = await ipc.djRequest(lastAsk, {
      year: now.getFullYear(),
      month: now.getMonth() + 1,
      hour: now.getHours(),
      current: player.value?.current?.track.video_id ?? null,
    });
    const have = new Set(s.tracks.map((x) => x.video_id));
    const fresh = more.tracks.filter((x) => !have.has(x.video_id));
    if (fresh.length === 0) return;
    const offset = s.tracks.length;
    const lines = more.lines
      .map((l) => ({ ...l, index: l.index + offset }))
      .filter((l) => l.index < offset + fresh.length);
    await addToQueue(fresh);
    setSet({ ...s, tracks: [...s.tracks, ...fresh], lines: [...s.lines, ...lines] });
  } catch {
    // The current set plays out; the next request starts a new one.
  } finally {
    extending = false;
  }
}

/** Asks the DJ (empty text: "for you") and plays the set. */
export async function ask(text: string) {
  if (busy()) return;
  const clean = text.trim();
  if (clean) setMessages((m) => [...m, { from: "me", text: clean }]);
  lastAsk = clean;
  setBusy(true);
  try {
    const now = new Date();
    const s = await ipc.djRequest(clean, {
      year: now.getFullYear(),
      month: now.getMonth() + 1,
      hour: now.getHours(),
      current: player.value?.current?.track.video_id ?? null,
    });
    setSet(s);
    say(s.intro);
    await playTracks(context(s), s.tracks, 0);
  } catch {
    const sorry = t("dj.notFound");
    setMessages((m) => [...m, { from: "dj", text: sorry }]);
    showToast(sorry, "error");
  } finally {
    setBusy(false);
  }
}

// Says a line when the song it introduces starts.
createRoot(() => {
  const spoken = new Set<string>();
  createEffect(
    on(
      () => player.value?.current?.track.video_id,
      (id) => {
        const s = set();
        if (!id || !s) return;
        const index = s.tracks.findIndex((x) => x.video_id === id);
        if (index >= 0 && index >= s.tracks.length - 2) void extend(s);
        const line = s.lines.find((l) => l.index === index);
        const key = `${s.title}:${index}`;
        if (line && !spoken.has(key)) {
          spoken.add(key);
          say(line.text);
        }
      },
    ),
  );
});
