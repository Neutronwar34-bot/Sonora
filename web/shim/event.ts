// Stand-in for `@tauri-apps/api/event`: an in-page event bus fed by web/core.
import { listenBus } from "../core/bus";

export interface Event<T> {
  event: string;
  id: number;
  payload: T;
}
export type EventCallback<T> = (event: Event<T>) => void;
export type UnlistenFn = () => void;

export async function listen<T>(name: string, cb: EventCallback<T>): Promise<UnlistenFn> {
  return listenBus(name, cb as EventCallback<unknown>);
}

export async function once<T>(name: string, cb: EventCallback<T>): Promise<UnlistenFn> {
  const off = listenBus(name, (e) => {
    off();
    (cb as EventCallback<unknown>)(e);
  });
  return off;
}

export async function emit(): Promise<void> {
  // The UI never emits to Rust; nothing listens on the web.
}
