// YouTube on the TV (src-tauri/src/tv.rs): paired TVs, the one playing now,
// and sending Sonora's queue there.
import { createSignal } from "solid-js";
import { t } from "../i18n";
import { ipc, type TvScreen } from "../ipc";
import { interpolatedPosition, player, playerActions, queue } from "./player";
import { showToast } from "./ui";

const [screens, setScreens] = createSignal<TvScreen[]>([]);
/** The TV playing Sonora's music now (null: it plays here). */
const [activeTv, setActiveTv] = createSignal<TvScreen | null>(null);
/** Whether the TV is playing (as far as Sonora's last command goes). */
const [tvPlaying, setTvPlaying] = createSignal(false);
const [pairing, setPairing] = createSignal(false);

export { activeTv, pairing, screens, setPairing, tvPlaying };

export async function loadTv() {
  try {
    setScreens(await ipc.tvScreens());
  } catch {
    // Nothing paired yet.
  }
}

function failed(e: unknown) {
  const detail = (e as { message?: string })?.message;
  showToast(detail ? `${t("tv.failed")} (${detail})` : t("tv.failed"), "error");
}

export async function pairTv(code: string): Promise<boolean> {
  try {
    const screen = await ipc.tvPair(code);
    await loadTv();
    showToast(t("tv.paired", { name: screen.name }), "success");
    return true;
  } catch (e) {
    failed(e);
    return false;
  }
}

export async function forgetTv(screen: TvScreen) {
  try {
    await ipc.tvForget(screen.id);
    if (activeTv()?.id === screen.id) setActiveTv(null);
    await loadTv();
  } catch (e) {
    failed(e);
  }
}

/** Sends what plays here (and what comes next) to the TV; Sonora pauses. */
export async function sendToTv(screen: TvScreen) {
  const q = queue.value;
  const entries = [
    ...(q?.current ? [q.current] : []),
    ...(q?.next_up ?? []),
    ...(q?.next_from_context ?? []),
  ];
  // Only songs YouTube knows (not files from this computer).
  const ids = entries
    .filter((e) => e.track.kind !== "local")
    .map((e) => e.track.video_id)
    .slice(0, 50);
  if (ids.length === 0) {
    showToast(t("tv.nothing"), "info");
    return;
  }
  try {
    await ipc.tvPlay(screen.id, ids, 0, Math.round(interpolatedPosition()));
    if (player.value?.status === "playing") void playerActions.toggle();
    setActiveTv(screen);
    setTvPlaying(true);
    showToast(t("tv.playing", { name: screen.name }), "success");
  } catch (e) {
    failed(e);
  }
}

export async function controlTv(action: "play" | "pause" | "next" | "previous" | "stop") {
  const tv = activeTv();
  if (!tv) return;
  try {
    await ipc.tvControl(tv.id, action);
    if (action === "play") setTvPlaying(true);
    if (action === "pause") setTvPlaying(false);
    if (action === "stop") {
      setActiveTv(null);
      setTvPlaying(false);
    }
  } catch (e) {
    failed(e);
  }
}
