import { describe, expect, it } from "vitest";
import { posterFor, splitTitle } from "./components";

describe("Swiss posters", () => {
  it("gives every page one of four compositions, always the same", () => {
    const ids = Array.from({ length: 200 }, (_, i) => `MPREb_${i}`);
    const seen = new Set(ids.map(posterFor));
    expect([...seen].sort()).toEqual([1, 2, 3, 4]);
    expect(posterFor("MPREb_abc")).toBe(posterFor("MPREb_abc"));
  });

  it("splits titles into a big first line and a smaller rest", () => {
    expect(splitTitle("OK Computer")).toEqual(["OK", "Computer"]);
    expect(splitTitle("The Dark Side of the Moon")).toEqual(["The Dark Side", "of the Moon"]);
    expect(splitTitle("Blackstar")).toEqual(["Blackstar", ""]);
  });
});
