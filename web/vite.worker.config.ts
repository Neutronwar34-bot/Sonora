// Bundles web/server/worker.ts into dist-web/_worker.js (Cloudflare Pages,
// advanced mode). Runs after the site build: `pnpm build:web`.
import { defineConfig } from "vite";

export default defineConfig({
  build: {
    ssr: "web/server/worker.ts",
    outDir: "dist-web",
    emptyOutDir: false,
    target: "es2022",
    copyPublicDir: false,
    rollupOptions: { output: { entryFileNames: "_worker.js", format: "es" } },
  },
  ssr: { target: "webworker", noExternal: true },
});
