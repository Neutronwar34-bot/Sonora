import { readFileSync } from "node:fs";
import { gzipSync } from "node:zlib";
import { describe, expect, it } from "vitest";
import { SLOT_NAMES } from "./contracts";
import { THEMES } from "./registry";
import { REQUIRED_TOKENS } from "./types";

// Budget from docs/03-rendimiento.md: JS + CSS per theme ≤ 60 KB gzip (target 30 KB).
const THEME_BUDGET_GZIP = 60 * 1024;

function read(path: string): string {
  return readFileSync(new URL(path, import.meta.url), "utf8");
}

function declaredTokens(css: string): Set<string> {
  return new Set([...css.matchAll(/(--[\w-]+)\s*:/g)].map((m) => m[1] as string));
}

const ids = [...Object.keys(THEMES), "_template"];

describe.each(ids)("theme %s", (id) => {
  const tokens = read(`./${id}/tokens.css`);
  const skin = read(`./${id}/skin.css`);

  it("scopes its tokens to [data-theme]", () => {
    expect(tokens).toContain(`[data-theme="${id}"]`);
  });

  it("defines every required token", () => {
    const declared = declaredTokens(tokens);
    const missing = REQUIRED_TOKENS.filter((t) => !declared.has(t));
    expect(missing).toEqual([]);
  });

  it("has a valid manifest", async () => {
    const manifest = (await import(`./${id}/manifest.ts`)).default;
    expect(manifest.id).toBe(id);
    expect(manifest.name.es && manifest.name.en).toBeTruthy();
    expect(["classic", "console", "editorial", "windows"]).toContain(manifest.shell);
    const rowHeight = tokens.match(/--row-height:\s*(\d+)px/)?.[1];
    expect(Number(rowHeight)).toBe(manifest.rowHeight);
  });

  it("only overrides known slots", async () => {
    const manifest = (await import(`./${id}/manifest.ts`)).default;
    if (!manifest.components) return;
    const slots = Object.keys((await manifest.components()).default);
    const known: readonly string[] = SLOT_NAMES;
    expect(slots.filter((s) => !known.includes(s))).toEqual([]);
  });

  it("keeps CSS within the size budget", () => {
    expect(gzipSync(tokens + skin).length).toBeLessThan(THEME_BUDGET_GZIP);
  });
});
