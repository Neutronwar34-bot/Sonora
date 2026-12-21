// Serves the built web version (dist-web) with Node, the same way Cloudflare
// Pages does: /api/* goes to dist-web/_worker.js, the rest are the static
// files (index.html for app routes). Also a way to host it on any machine
// with Node: `pnpm build:web && pnpm serve:web` (PORT, default 8788).
import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, normalize } from "node:path";
import { pathToFileURL } from "node:url";

const root = "dist-web";
const port = Number(process.env.PORT ?? 8788);
const worker = (await import(pathToFileURL(join(root, "_worker.js")).href)).default;

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".css": "text/css",
  ".wasm": "application/wasm",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".woff2": "font/woff2",
  ".woff": "font/woff",
  ".mp4": "video/mp4",
};

const ASSETS = {
  async fetch(req) {
    const path = decodeURIComponent(new URL(req.url).pathname);
    let file = normalize(join(root, path));
    if (!file.startsWith(normalize(root)) || !existsSync(file) || statSync(file).isDirectory()) {
      file = join(root, "index.html");
    }
    const body = createReadStream(file);
    return new Response(body, {
      headers: { "content-type": TYPES[extname(file)] ?? "application/octet-stream" },
    });
  },
};

createServer(async (req, res) => {
  const chunks = [];
  for await (const c of req) chunks.push(c);
  const headers = new Headers();
  for (const [k, v] of Object.entries(req.headers)) if (typeof v === "string") headers.set(k, v);
  const request = new Request(`http://localhost:${port}${req.url}`, {
    method: req.method,
    headers,
    body: req.method === "GET" || req.method === "HEAD" ? undefined : Buffer.concat(chunks),
    duplex: "half",
  });
  try {
    const answer = await worker.fetch(request, { ASSETS });
    res.writeHead(answer.status, Object.fromEntries(answer.headers));
    if (answer.body) for await (const chunk of answer.body) res.write(chunk);
    res.end();
  } catch (e) {
    res.writeHead(502).end(String(e));
  }
}).listen(port, () => console.log(`Sonora web: http://localhost:${port}`));
