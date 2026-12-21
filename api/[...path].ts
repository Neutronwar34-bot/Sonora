// Vercel (Edge Functions): /api/* goes to the same handler as Cloudflare.
// The static site is `dist-web` (see vercel.json).
import { handle } from "../web/server/handler";

export const config = { runtime: "edge" };

export default async function vercel(req: Request): Promise<Response> {
  return (await handle(req)) ?? new Response("not found", { status: 404 });
}
