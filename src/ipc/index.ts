// Typed IPC entry point. The only module (with bindings.ts) allowed to talk to Tauri.
import { type AppError, commands, events } from "./bindings";

export type {
  AppError,
  AppearanceSettings,
  SearchFilter,
  SearchPage,
  Settings,
  SettingsPatch,
  ShelfItem,
  Suggestions,
  Track,
} from "./bindings";

export { events };

/** Error thrown by `call` when a command returns `AppError`. */
export class IpcError extends Error {
  readonly code: AppError["code"];

  constructor(err: AppError) {
    super(err.message);
    this.name = "IpcError";
    this.code = err.code;
  }
}

type Result<T, E> = { status: "ok"; data: T } | { status: "error"; error: E };

/** Awaits a generated command and unwraps its `Result`, throwing `IpcError` on failure. */
export async function call<T>(pending: Promise<Result<T, AppError>>): Promise<T> {
  const res = await pending;
  if (res.status === "error") throw new IpcError(res.error);
  return res.data;
}

export const ipc = {
  appReady: () => call(commands.appReady()),
  settingsGet: () => call(commands.settingsGet()),
  settingsSet: (patch: Parameters<typeof commands.settingsSet>[0]) =>
    call(commands.settingsSet(patch)),
  ytmSearch: (
    query: string,
    filter: Parameters<typeof commands.ytmSearch>[1] = null,
    continuation: string | null = null,
  ) => call(commands.ytmSearch(query, filter, continuation)),
  ytmSuggestions: (query: string) => call(commands.ytmSuggestions(query)),
};
