// Sonora's DJ (T5.8): the current set, what the DJ says, and its voice.
// Rust picks the songs and writes the lines; this store plays the set,
// follows the playing song and says each line when its song starts.
import { createEffect, createRoot, createSignal, on } from "solid-js";
import { playTracks } from "../hooks/trackActions";
import { t } from "../i18n";
import { type DjSet, ipc } from "../ipc";
import { player } from "./player";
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

/** Whether this WebView can speak (the Windows WebView can; Android's can't). */
export const canSpeak = () => typeof window !== "undefined" && "speechSynthesis" in window;

function say(text: string) {
  setMessages((m) => [...m, { from: "dj", text }]);
  if (!voice() || !canSpeak()) return;
  const u = new SpeechSynthesisUtterance(text);
  const lang = document.documentElement.lang || "es";
  u.lang = lang.startsWith("en") ? "en-US" : "es-ES";
  u.rate = 1.02;
  window.speechSynthesis.cancel();
  window.speechSynthesis.speak(u);
}

/** Asks the DJ (empty text: "for you") and plays the set. */
export async function ask(text: string) {
  if (busy()) return;
  const clean = text.trim();
  if (clean) setMessages((m) => [...m, { from: "me", text: clean }]);
  setBusy(true);
  try {
    const now = new Date();
    const s = await ipc.djRequest(clean, {
      year: now.getFullYear(),
      month: now.getMonth() + 1,
      hour: now.getHours(),
    });
    setSet(s);
    say(s.intro);
    await playTracks({ kind: "tracks" }, s.tracks, 0);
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
