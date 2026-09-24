import { describe, expect, it } from "vitest";
import en from "./en";
import es from "./es";
import { detectLocale, locale, setLanguage, t } from "./index";

describe("i18n", () => {
  it("detects supported locales from BCP-47 tags", () => {
    expect(detectLocale(["en-US", "es-ES"])).toBe("en");
    expect(detectLocale(["fr-FR", "es-MX"])).toBe("es");
    expect(detectLocale(["de"])).toBe("es");
  });

  it("interpolates params", () => {
    expect(t("search.resultsFor", { query: "Björk" })).toBe("Resultados para «Björk»");
  });

  it("switches language at runtime", async () => {
    await setLanguage("en");
    expect(locale()).toBe("en");
    expect(t("nav.home")).toBe("Home");
    await setLanguage("es");
    expect(t("nav.home")).toBe("Inicio");
  });

  it("has no empty translations", () => {
    for (const messages of [es, en]) {
      expect(Object.values(messages).filter((v) => v.trim() === "")).toEqual([]);
    }
  });
});
