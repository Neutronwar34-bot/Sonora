import type { RouteDefinition } from "@solidjs/router";
import { lazy } from "solid-js";
import { isWeb } from "./lib/platform";

// Every route from docs/specs/ui-shell-and-views.md; views load on demand.
export const routes: RouteDefinition[] = [
  { path: "/", component: lazy(() => import("./views/Home")) },
  { path: "/search", component: lazy(() => import("./views/Search")) },
  { path: "/artist/:id", component: lazy(() => import("./views/Artist")) },
  { path: "/album/:id", component: lazy(() => import("./views/Album")) },
  { path: "/playlist/:id", component: lazy(() => import("./views/Playlist")) },
  { path: "/library", component: lazy(() => import("./views/Library")) },
  { path: "/liked", component: lazy(() => import("./views/Liked")) },
  { path: "/downloads", component: lazy(() => import("./views/Downloads")) },
  { path: "/history", component: lazy(() => import("./views/History")) },
  { path: "/explore", component: lazy(() => import("./views/Explore")) },
  {
    path: "/explore/mood/:params",
    component: lazy(() => import("./views/Explore").then((m) => ({ default: m.MoodView }))),
  },
  { path: "/stats", component: lazy(() => import("./views/Stats")) },
  { path: "/dj", component: lazy(() => import("./views/Dj")) },
  { path: "/friends", component: lazy(() => import("./views/Friends")) },
  { path: "/sync", component: lazy(() => import("./views/Sync")) },
  { path: "/settings/*section", component: lazy(() => import("./views/Settings")) },
  { path: "/now-playing", component: lazy(() => import("./views/NowPlaying")) },
  ...(import.meta.env.DEV
    ? [{ path: "/dev/list", component: lazy(() => import("./views/DevList")) }]
    : []),
  { path: "*404", component: lazy(() => import("./views/NotFound")) },
];

/** Loads the code of the main screens ahead (the start screen waits for
 *  it), so the first visit to Library or Search opens at once. */
export function preloadMainViews(): Promise<unknown> {
  const main = ["/", "/search", "/library", "/liked", "/playlist/:id", "/now-playing"];
  return Promise.all(
    routes
      .filter((r) => main.includes(String(r.path)))
      .map((r) => (r.component as { preload?: () => Promise<unknown> } | undefined)?.preload?.()),
  );
}

/** Main navigation entries, in display order. */
const ALL_NAV_ITEMS = [
  { href: "/", key: "nav.home", icon: "home" },
  { href: "/search", key: "nav.search", icon: "search" },
  { href: "/library", key: "nav.library", icon: "library" },
  { href: "/liked", key: "nav.liked", icon: "heart" },
  { href: "/downloads", key: "nav.downloads", icon: "download" },
  { href: "/history", key: "nav.history", icon: "history" },
  { href: "/explore", key: "nav.explore", icon: "compass" },
  { href: "/dj", key: "nav.dj", icon: "dj" },
  { href: "/sync", key: "nav.sync", icon: "sync" },
  { href: "/stats", key: "nav.stats", icon: "chart" },
  { href: "/settings", key: "nav.settings", icon: "settings" },
  // Last: the Terminal theme maps digits 1–9 and 0 to the first ten entries.
  { href: "/friends", key: "nav.friends", icon: "users" },
] as const;

/** Sections that need the desktop app (downloads, the DJ, sync, stats and
 *  friends live in Rust and the Sonora cloud): the web version hides them. */
const DESKTOP_ONLY = new Set(["/downloads", "/dj", "/sync", "/stats", "/friends"]);

export const NAV_ITEMS = isWeb
  ? ALL_NAV_ITEMS.filter((n) => !DESKTOP_ONLY.has(n.href))
  : ALL_NAV_ITEMS;
