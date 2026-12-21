/// <reference types="vitest/config" />
import process from "node:process";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";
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

const web = (path: string) => fileURLToPath(new URL(`./web/${path}`, import.meta.url));

/**
 * Web version (`--mode web`, see web/): Tauri's API is replaced by the
 * browser core, and the dev server answers /api like the deployed site.
 */
const webMode = {
  alias: [
    { find: "@tauri-apps/api/core", replacement: web("shim/core.ts") },
    { find: "@tauri-apps/api/event", replacement: web("shim/event.ts") },
    { find: "@tauri-apps/api/window", replacement: web("shim/window.ts") },
    { find: "@tauri-apps/api/webview", replacement: web("shim/webview.ts") },
  ],
  /** Google refuses its artwork to pages of other sites that send a Referer. */
  html: {
    name: "sonora-web-html",
    transformIndexHtml: (html: string) =>
      html.replace("<head>", '<head>\n    <meta name="referrer" content="no-referrer" />'),
  } satisfies Plugin,
  devApi: {
    name: "sonora-web-api",
    configureServer(server) {
      server.middlewares.use(async (req, res, next) => {
        if (!req.url?.startsWith("/api/")) return next();
        try {
          const { handle } = (await server.ssrLoadModule("/web/server/handler.ts")) as {
            handle: (r: Request) => Promise<Response | null>;
          };
          const chunks: Buffer[] = [];
          for await (const c of req) chunks.push(c as Buffer);
          const headers = new Headers();
          for (const [k, v] of Object.entries(req.headers)) {
            if (typeof v === "string") headers.set(k, v);
          }
          const request = new Request(`http://localhost${req.url}`, {
            method: req.method,
            headers,
            body: req.method === "GET" || req.method === "HEAD" ? undefined : Buffer.concat(chunks),
          });
          const answer = await handle(request);
          if (!answer) return next();
          res.statusCode = answer.status;
          for (const [k, v] of answer.headers) res.setHeader(k, v);
          if (answer.body) {
            for await (const chunk of answer.body as unknown as AsyncIterable<Uint8Array>) {
              res.write(chunk);
            }
          }
          res.end();
        } catch (e) {
          res.statusCode = 502;
          res.end(String(e));
        }
      });
    },
  } satisfies Plugin,
};

// https://vite.dev/config/
export default defineConfig(({ mode }) => ({
  plugins: [
    solid({ hot: !process.env.VITEST }),
    ...(mode === "web" ? [webMode.html, webMode.devApi] : []),
  ],
  resolve: mode === "web" ? { alias: webMode.alias } : undefined,
  // _routes.json: Cloudflare runs the worker for /api only.
  publicDir: mode === "web" ? "web/public" : "public",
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
    outDir: mode === "web" ? "dist-web" : "dist",
    // Read by scripts/perf.mjs to compute initial and per-theme bundle sizes.
    manifest: true,
  },
  test: {
    environment: "jsdom",
    // Threads start faster than forked processes on slow machines.
    pool: "threads",
    include: ["src/**/*.test.{ts,tsx}", "web/**/*.test.ts"],
  },
}));
