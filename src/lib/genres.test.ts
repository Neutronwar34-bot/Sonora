import { describe, expect, it } from "vitest";
import { genreOfTitle, orderByTaste } from "./genres";

describe("genres", () => {
  it("recognizes genres in tile titles", () => {
    expect(genreOfTitle("Reguetón")).toBe("reggaeton");
    expect(genreOfTitle("Reggaeton")).toBe("reggaeton");
    expect(genreOfTitle("Música electrónica")).toBe("electronic");
    expect(genreOfTitle("Hip hop")).toBe("hiphop");
    expect(genreOfTitle("Relax")).toBe(null);
  });

  it("puts played genres first and never-played ones last", () => {
    const tiles = ["Reggaeton", "Relax", "Rock", "Electrónica", "Pop"].map((title) => ({ title }));
    const taste = [
      { genre: "electronic", weight: 0.3 },
      { genre: "rock", weight: 0.6 },
    ];
    expect(orderByTaste(tiles, taste).map((t) => t.title)).toEqual([
      "Rock",
      "Electrónica",
      "Relax",
      "Reggaeton",
      "Pop",
    ]);
    // No taste yet: unchanged.
    expect(orderByTaste(tiles, []).map((t) => t.title)).toEqual(tiles.map((t) => t.title));
  });
});
