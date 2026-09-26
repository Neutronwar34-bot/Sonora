import { describe, expect, it } from "vitest";
import { mergeSuggestions } from "./SearchBox";

describe("mergeSuggestions", () => {
  it("puts recent searches first and drops repeated suggestions", () => {
    const items = mergeSuggestions(["Daft Punk"], ["daft punk", "daft punk get lucky"]);
    expect(items).toEqual([
      { text: "Daft Punk", recent: true },
      { text: "daft punk get lucky", recent: false },
    ]);
  });

  it("caps the list", () => {
    const remote = Array.from({ length: 20 }, (_, i) => `q${i}`);
    expect(mergeSuggestions(["a"], remote, 8)).toHaveLength(8);
  });
});
