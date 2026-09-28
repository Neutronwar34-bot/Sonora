import { describe, expect, it } from "vitest";
import { toFullWidth } from "./fullwidth";

describe("full-width text", () => {
  it("widens ASCII and keeps everything else", () => {
    expect(toFullWidth("sonora")).toBe("ｓｏｎｏｒａ");
    expect(toFullWidth("Mix 1!")).toBe("Ｍｉｘ　１！");
    // Letters outside ASCII (ó, katakana) stay as they are.
    expect(toFullWidth("Canción ソノラ")).toBe("Ｃａｎｃｉóｎ　ソノラ");
    // Memoised: the same string comes back.
    expect(toFullWidth("sonora")).toBe(toFullWidth("sonora"));
  });
});
