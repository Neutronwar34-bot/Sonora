// Connect (docs/specs/cloud.md, T5.0): the other devices of this Sonora
// account, and remote control of the one that is playing. Rust polls the
// cloud; this store only mirrors the list and sends intents.
import { createSignal } from "solid-js";
import { t } from "../i18n";
import { type ConnectCommand, type ConnectDevice, events, ipc } from "../ipc";
import { player } from "./player";
import { showToast } from "./ui";

const [devices, setDevices] = createSignal<ConnectDevice[]>([]);
/** When the list arrived (performance.now()), to advance remote positions. */
const [receivedAt, setReceivedAt] = createSignal(0);
/** Remote device picked in the device menu while nothing plays here. */
const [picked, setPicked] = createSignal<string | null>(null);
const [deviceName, setDeviceName] = createSignal("");

export { deviceName, devices };

let started = false;

export async function loadConnect(): Promise<void> {
  if (started) return;
  started = true;
  await events.connectDevicesChanged.listen((e) => {
    setDevices(e.payload);
    setReceivedAt(performance.now());
  });
  try {
    const info = await ipc.connectInfo();
    setDeviceName(info.name);
    setDevices(info.devices);
    setReceivedAt(performance.now());
  } catch {
    // Not signed in or cloud unavailable: no devices.
  }
}

export function localActive(): boolean {
  const s = player.value?.status;
  return s === "playing" || s === "buffering" || s === "loading";
}

/** The device the player controls when nothing plays here, if any. */
export function activeRemote(): ConnectDevice | null {
  if (localActive()) return null;
  const list = devices();
  return (
    list.find((d) => d.playing) ?? list.find((d) => d.id === picked() && d.track != null) ?? null
  );
}

/** Remote position now, advanced since the list arrived while it plays. */
export function remotePosition(d: ConnectDevice, now = performance.now()): number {
  const ms = d.playing ? d.position_ms + (now - receivedAt()) : d.position_ms;
  return d.duration_ms > 0 ? Math.min(ms, d.duration_ms) : ms;
}

function patch(id: string, change: Partial<ConnectDevice>) {
  setDevices((list) => list.map((d) => (d.id === id ? { ...d, ...change } : d)));
}

async function send(d: ConnectDevice, command: ConnectCommand) {
  try {
    await ipc.connectCommand(d.id, command);
  } catch (e) {
    showToast(t("connect.failed", { error: String(e) }), "error");
  }
}

/** Player controls aimed at a remote device (optimistic, Rust confirms). */
export function remoteActions(d: ConnectDevice) {
  return {
    toggle: () => {
      patch(d.id, { playing: !d.playing, position_ms: remotePosition(d) });
      setReceivedAt(performance.now());
      return send(d, { type: d.playing ? "pause" : "play" });
    },
    next: () => send(d, { type: "next" }),
    previous: () => send(d, { type: "previous" }),
    seek: (ms: number) => {
      patch(d.id, { position_ms: ms });
      setReceivedAt(performance.now());
      return send(d, { type: "seek", position_ms: Math.round(ms) });
    },
    setVolume: (v: number) => {
      patch(d.id, { volume: v });
      return send(d, { type: "volume", volume: v });
    },
  };
}

export function pickRemote(id: string | null) {
  setPicked(id);
}

export async function transferHere(d: ConnectDevice) {
  try {
    await ipc.connectTransferHere(d.id);
    setPicked(null);
    showToast(t("connect.movingHere", { name: d.name }));
  } catch (e) {
    showToast(t("connect.failed", { error: String(e) }), "error");
  }
}

export async function transferTo(d: ConnectDevice) {
  try {
    await ipc.connectTransferTo(d.id);
    setPicked(d.id);
    showToast(t("connect.movedTo", { name: d.name }));
  } catch (e) {
    showToast(t("connect.failed", { error: String(e) }), "error");
  }
}

export async function renameDevice(name: string) {
  await ipc.connectSetName(name);
  setDeviceName(name.trim());
}
