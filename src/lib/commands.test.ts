import { describe, expect, it } from "vitest";
import { complete, parseCommand, parseTime } from "./commands";

describe("parseTime", () => {
  it("reads m:ss, h:mm:ss and plain seconds", () => {
    expect(parseTime("2:31")).toBe(151_000);
    expect(parseTime("1:02:03")).toBe(3_723_000);
    expect(parseTime("95")).toBe(95_000);
  });

  it("rejects malformed times", () => {
    expect(parseTime("2:61")).toBeNull();
    expect(parseTime("a:10")).toBeNull();
    expect(parseTime("")).toBeNull();
  });
});

describe("parseCommand", () => {
  it("parses commands with arguments", () => {
    expect(parseCommand("play  paranoid android ")).toEqual({
      kind: "play",
      query: "paranoid android",
    });
    expect(parseCommand("VOL 40")).toEqual({ kind: "vol", value: 40 });
    expect(parseCommand("seek 1:30")).toEqual({ kind: "seek", ms: 90_000 });
    expect(parseCommand("shuffle on")).toEqual({ kind: "shuffle", on: true });
    expect(parseCommand("repeat one")).toEqual({ kind: "repeat", mode: "one" });
    expect(parseCommand("theme Neo")).toEqual({ kind: "theme", id: "neo" });
    expect(parseCommand("next")).toEqual({ kind: "next" });
    expect(parseCommand("   ")).toEqual({ kind: "empty" });
  });

  it("reports unknown commands and bad arguments", () => {
    expect(parseCommand("vol 140")).toEqual({ kind: "error", reason: "argument", name: "vol" });
    expect(parseCommand("repeat twice")).toMatchObject({ reason: "argument" });
    expect(parseCommand("play")).toMatchObject({ reason: "argument" });
    expect(parseCommand("rm -rf")).toEqual({ kind: "error", reason: "unknown", name: "rm" });
  });
});

describe("complete", () => {
  it("completes a unique command name with a trailing space", () => {
    expect(complete("sh").line).toBe("shuffle ");
    expect(complete("se")).toEqual({ line: "se", candidates: ["seek", "search"] });
  });

  it("completes arguments, including theme ids", () => {
    expect(complete("repeat o")).toEqual({ line: "repeat o", candidates: ["off", "one"] });
    expect(complete("repeat a").line).toBe("repeat all");
    expect(complete("theme te", ["neo", "terminal", "brutal"]).line).toBe("theme terminal");
  });
});
