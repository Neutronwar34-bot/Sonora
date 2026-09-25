import { describe, expect, it } from "vitest";
import { actionFor, DEFAULT_SHORTCUTS, parseAccelerator, resolveShortcuts } from "./shortcuts";

const key = (init: KeyboardEventInit, target?: HTMLElement) => {
  const e = new KeyboardEvent("keydown", init);
  if (target) Object.defineProperty(e, "target", { value: target });
  return e;
};

describe("shortcuts", () => {
  it("parses accelerators", () => {
    expect(parseAccelerator("Ctrl+Shift+Q")).toEqual({
      ctrl: true,
      shift: true,
      alt: false,
      key: "q",
    });
    expect(parseAccelerator("Ctrl+,")?.key).toBe(",");
    expect(parseAccelerator("Ctrl++")?.key).toBe("+");
    expect(parseAccelerator("")).toBeNull();
    expect(parseAccelerator("Ctrl+A+B")).toBeNull();
  });

  it("finds actions for the default table", () => {
    const table = resolveShortcuts({});
    expect(actionFor(table, key({ key: " " }), false)).toBe("toggle");
    expect(actionFor(table, key({ key: "ArrowRight", ctrlKey: true }), false)).toBe("next");
    expect(actionFor(table, key({ key: "ArrowRight", shiftKey: true }), false)).toBe("seekForward");
    expect(actionFor(table, key({ key: "Q", ctrlKey: true, shiftKey: true }), false)).toBe("queue");
    expect(actionFor(table, key({ key: "l", metaKey: true }), true)).toBe("like");
    expect(actionFor(table, key({ key: "l", ctrlKey: true }), true)).toBeNull();
    expect(actionFor(table, key({ key: "x" }), false)).toBeNull();
  });

  it("ignores plain keys while typing but not Ctrl combos", () => {
    const table = resolveShortcuts({});
    const input = document.createElement("input");
    expect(actionFor(table, key({ key: "m" }, input), false)).toBeNull();
    expect(actionFor(table, key({ key: " " }, input), false)).toBeNull();
    expect(actionFor(table, key({ key: "ArrowUp", ctrlKey: true }, input), false)).toBe("volumeUp");
    const button = document.createElement("button");
    expect(actionFor(table, key({ key: " " }, button), false)).toBeNull();
  });

  it("applies overrides and disabled entries", () => {
    const table = resolveShortcuts({ toggle: "K", mute: "" });
    expect(actionFor(table, key({ key: "k" }), false)).toBe("toggle");
    expect(actionFor(table, key({ key: " " }), false)).toBeNull();
    expect(actionFor(table, key({ key: "m" }), false)).toBeNull();
    expect(Object.keys(DEFAULT_SHORTCUTS)).toContain("settings");
  });
});
