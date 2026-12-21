// Stand-in for `@tauri-apps/api/core` in the web build (vite --mode web):
// commands go to the browser core (web/core) instead of Rust.
import { dispatch } from "../core/commands";

let nextChannel = 1;

/** Same surface as Tauri's Channel: the core keeps the object and calls `onmessage`. */
export class Channel<T = unknown> {
  readonly id = nextChannel++;
  onmessage: (message: T) => void = () => undefined;
  toJSON(): string {
    return `__CHANNEL__:${this.id}`;
  }
}

export function invoke<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  return dispatch(cmd, args) as Promise<T>;
}

export function isTauri(): boolean {
  return false;
}

export function convertFileSrc(path: string): string {
  return path;
}
