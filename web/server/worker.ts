// Cloudflare Pages (advanced mode): `dist-web/_worker.js` answers /api/* and
// hands everything else to the static files of the site.
import { handle } from "./handler";

interface Env {
  ASSETS: { fetch(req: Request): Promise<Response> };
}

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    return (await handle(req)) ?? env.ASSETS.fetch(req);
  },
};
