// Typed IPC entry point. The only module (with bindings.ts) allowed to talk to Tauri.
import { Channel } from "@tauri-apps/api/core";
import { type AppError, commands, events, type PositionUpdate } from "./bindings";

export type {
  AppError,
  AppearanceSettings,
  PlaybackState,
  PlayContext,
  PlayerStateView,
  PositionUpdate,
  QueueEntry,
  QueueView,
  RepeatMode,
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

type Args<F extends (...a: never[]) => unknown> = Parameters<F>;

export const ipc = {
  appReady: () => call(commands.appReady()),
  settingsGet: () => call(commands.settingsGet()),
  settingsSet: (patch: Args<typeof commands.settingsSet>[0]) => call(commands.settingsSet(patch)),
  ytmSearch: (
    query: string,
    filter: Args<typeof commands.ytmSearch>[1] = null,
    continuation: string | null = null,
  ) => call(commands.ytmSearch(query, filter, continuation)),
  ytmSuggestions: (query: string) => call(commands.ytmSuggestions(query)),
  libSearch: (query: string, limit: number) => call(commands.libSearch(query, limit)),

  playerPlay: (...a: Args<typeof commands.playerPlay>) => call(commands.playerPlay(...a)),
  playerToggle: () => commands.playerToggle(),
  playerPause: () => commands.playerPause(),
  playerResume: () => commands.playerResume(),
  playerNext: () => commands.playerNext(),
  playerPrevious: () => commands.playerPrevious(),
  playerSeek: (ms: number) => commands.playerSeek(Math.max(0, Math.round(ms))),
  playerSetVolume: (v: number) => commands.playerSetVolume(v),
  playerSetMuted: (m: boolean) => commands.playerSetMuted(m),
  playerSetShuffle: (on: boolean) => commands.playerSetShuffle(on),
  playerSetRepeat: (...a: Args<typeof commands.playerSetRepeat>) => commands.playerSetRepeat(...a),
  playerState: () => commands.playerState(),
  /** Opens the 4 Hz position stream; `onPosition` runs for every update. */
  playerSubscribePosition: (onPosition: (p: PositionUpdate) => void) => {
    const channel = new Channel<PositionUpdate>();
    channel.onmessage = onPosition;
    return commands.playerSubscribePosition(channel);
  },

  queueGet: (offset: number, limit: number) => commands.queueGet(offset, limit),
  queuePlayNext: (...a: Args<typeof commands.queuePlayNext>) => call(commands.queuePlayNext(...a)),
  queueAdd: (...a: Args<typeof commands.queueAdd>) => call(commands.queueAdd(...a)),
  queueRemove: (entryIds: number[]) => commands.queueRemove(entryIds),
  queueMove: (entryId: number, index: number) => commands.queueMove(entryId, index),
  queueClear: () => commands.queueClear(),
};
