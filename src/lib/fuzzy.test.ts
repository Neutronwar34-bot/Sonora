import { describe, expect, it } from "vitest";
import { filterByQuery, matchScore } from "./fuzzy";

describe("matchScore", () => {
  it("ignores case and accents and needs every word", () => {
    expect(matchScore("Ir a Estadísticas", "estadis")).toBeGreaterThan(0);
    expect(matchScore("Activar aleatorio", "ALEAT act")).toBeGreaterThan(0);
    expect(matchScore("Activar aleatorio", "aleatorio repetir")).toBe(0);
    expect(matchScore("anything", "  ")).toBe(1);
  });

  it("prefers prefixes and word starts", () => {
    expect(matchScore("tema Brutal", "tema")).toBeGreaterThan(matchScore("Cambiar tema", "tema"));
    expect(matchScore("Cambiar tema", "tema")).toBeGreaterThan(matchScore("sistemas", "tema"));
  });
});

describe("filterByQuery", () => {
  it("keeps matches, best first, stable otherwise", () => {
    const items = ["Ir a Descargas", "Descargas pendientes", "Ajustes", "Borrar descargas"];
    expect(filterByQuery(items, (x) => x, "descargas")).toEqual([
      "Descargas pendientes",
      "Ir a Descargas",
      "Borrar descargas",
    ]);
  });
});
