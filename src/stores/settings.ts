// Reactive copy of the settings owned by Rust. Updated by `settings-changed` events.
import { createStore, reconcile } from "solid-js/store";
import { events, ipc, type Settings, type SettingsPatch } from "../ipc";

const [settings, setSettings] = createStore<{ value: Settings | null }>({ value: null });

export { settings };

let listening = false;

/** Loads settings from Rust and subscribes to changes. Safe to call more than once. */
export async function loadSettings(): Promise<Settings> {
  if (!listening) {
    listening = true;
    await events.settingsChanged.listen((e) => {
      setSettings("value", reconcile(e.payload.settings));
    });
  }
  const value = await ipc.settingsGet();
  setSettings("value", reconcile(value));
  return value;
}

export function updateSettings(patch: SettingsPatch): Promise<Settings> {
  return ipc.settingsSet(patch);
}
