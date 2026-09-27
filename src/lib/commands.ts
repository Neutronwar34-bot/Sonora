// The Terminal theme's command line (`sonora>`): parsing and Tab completion.
// Pure functions; the component runs the parsed command.

export const COMMAND_NAMES = [
  "play",
  "queue",
  "next",
  "prev",
  "vol",
  "seek",
  "shuffle",
  "repeat",
  "like",
  "dl",
  "theme",
  "search",
  "help",
] as const;

export type CommandName = (typeof COMMAND_NAMES)[number];

export type Command =
  | { kind: "play"; query: string }
  | { kind: "search"; query: string }
  | { kind: "vol"; value: number }
  | { kind: "seek"; ms: number }
  | { kind: "shuffle"; on: boolean }
  | { kind: "repeat"; mode: "off" | "all" | "one" }
  | { kind: "theme"; id: string }
  | { kind: "queue" | "next" | "prev" | "like" | "dl" | "help" }
  | { kind: "empty" }
  | { kind: "error"; reason: "unknown" | "argument"; name: string };

/** "2:31", "1:02:03" or "95" (seconds) → ms; null when malformed. */
export function parseTime(text: string): number | null {
  if (!/^\d+(:\d{1,2}){0,2}$/.test(text)) return null;
  const parts = text.split(":").map(Number);
  let seconds = 0;
  for (const [i, n] of parts.entries()) {
    if (i > 0 && n >= 60) return null;
    seconds = seconds * 60 + n;
  }
  return seconds * 1000;
}

export function parseCommand(line: string): Command {
  const trimmed = line.trim();
  if (!trimmed) return { kind: "empty" };
  const space = trimmed.search(/\s/);
  const name = (space < 0 ? trimmed : trimmed.slice(0, space)).toLowerCase();
  const arg = space < 0 ? "" : trimmed.slice(space + 1).trim();
  const bad = { kind: "error", reason: "argument", name } as const;
  switch (name) {
    case "play":
    case "search":
      return arg ? { kind: name, query: arg } : bad;
    case "vol": {
      const v = Number(arg);
      return arg && Number.isFinite(v) && v >= 0 && v <= 100 ? { kind: "vol", value: v } : bad;
    }
    case "seek": {
      const ms = parseTime(arg);
      return ms == null ? bad : { kind: "seek", ms };
    }
    case "shuffle":
      return arg === "on" || arg === "off" ? { kind: "shuffle", on: arg === "on" } : bad;
    case "repeat":
      return arg === "off" || arg === "all" || arg === "one" ? { kind: "repeat", mode: arg } : bad;
    case "theme":
      return arg ? { kind: "theme", id: arg.toLowerCase() } : bad;
    case "queue":
    case "next":
    case "prev":
    case "like":
    case "dl":
    case "help":
      return { kind: name };
    default:
      return { kind: "error", reason: "unknown", name };
  }
}

/** Arguments offered by Tab after a command name. */
function argumentsFor(name: string, themes: readonly string[]): readonly string[] {
  switch (name) {
    case "shuffle":
      return ["on", "off"];
    case "repeat":
      return ["off", "all", "one"];
    case "theme":
      return themes;
    default:
      return [];
  }
}

/** Longest common prefix of the candidates. */
function commonPrefix(words: readonly string[]): string {
  if (words.length === 0) return "";
  let prefix = words[0] ?? "";
  for (const w of words) {
    while (!w.startsWith(prefix)) prefix = prefix.slice(0, -1);
  }
  return prefix;
}

/**
 * Tab completion: completes the command name or its argument as far as it is
 * unambiguous. Returns the new line and the candidates (for listing them).
 */
export function complete(
  line: string,
  themes: readonly string[] = [],
): { line: string; candidates: string[] } {
  const space = line.indexOf(" ");
  if (space < 0) {
    const word = line.toLowerCase();
    const candidates = COMMAND_NAMES.filter((c) => c.startsWith(word));
    if (candidates.length === 1) return { line: `${candidates[0]} `, candidates };
    const prefix = commonPrefix(candidates);
    return { line: prefix.length > word.length ? prefix : line, candidates };
  }
  const name = line.slice(0, space).toLowerCase();
  const word = line.slice(space + 1).toLowerCase();
  const candidates = argumentsFor(name, themes).filter((a) => a.startsWith(word));
  if (candidates.length === 1) return { line: `${name} ${candidates[0]}`, candidates };
  const prefix = commonPrefix(candidates);
  return { line: prefix.length > word.length ? `${name} ${prefix}` : line, candidates };
}
