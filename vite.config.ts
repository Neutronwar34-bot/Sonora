/// <reference types="vitest/config" />
import process from "node:process";
import { defineConfig } from "vite";
import solid from "vite-plugin-solid";

const host = process.env.TAURI_DEV_HOST;

interface CssRule {
  type: string;
  selectors: string[];
  parent?: { type: string; name?: string; params?: string };
  clone(over: { selectors: string[] }): CssRule;
  after(node: unknown): void;
  remove(): void;
}
interface CssAtRule {
  append(node: unknown): void;
}

/**
 * Hover effects only with a real mouse (T5.44): on a phone, a finger that
 * lands on a card to scroll briefly "hovered" it (background, play button,
 * Brutal's accent fill) and it flickered. Every `:hover` rule, from the base
 * and from every theme, moves into `@media (hover: hover)`.
 */
const hoverOnlyWithMouse = {
  postcssPlugin: "sonora-hover-only-with-mouse",
  Rule(rule: CssRule, helpers: { AtRule: new (o: { name: string; params: string }) => CssAtRule }) {
    const hover = rule.selectors.filter((s) => s.includes(":hover"));
    if (hover.length === 0) return;
    if (rule.parent?.type === "atrule" && rule.parent.params?.includes("hover: hover")) return;
    const media = new helpers.AtRule({ name: "media", params: "(hover: hover)" });
    media.append(rule.clone({ selectors: hover }));
    rule.after(media);
    const rest = rule.selectors.filter((s) => !s.includes(":hover"));
    if (rest.length > 0) rule.selectors = rest;
    else rule.remove();
  },
};

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [solid({ hot: !process.env.VITEST })],
  css: { postcss: { plugins: [hoverOnlyWithMouse] } },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // TAURI_ENV_PLATFORM tells an Android build apart without guessing.
  envPrefix: ["VITE_", "TAURI_ENV_"],
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    // 3. tell Vite to ignore watching `src-tauri`
    watch: { ignored: ["**/src-tauri/**", "**/target/**"] },
  },
  build: {
    target: "es2022",
    // Read by scripts/perf.mjs to compute initial and per-theme bundle sizes.
    manifest: true,
  },
  test: {
    environment: "jsdom",
    // Threads start faster than forked processes on slow machines.
    pool: "threads",
    include: ["src/**/*.test.{ts,tsx}"],
  },
}));
