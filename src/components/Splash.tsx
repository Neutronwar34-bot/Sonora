// Start screen (T5.33, T5.39): Sonora's animated logo and how much is loaded
// (a percentage) while the essentials load — settings, the library, the main
// screens' code, the theme's fonts and the covers of the home tiles — then a
// fade into the app. It used to give up after 8 s, and a big library then
// opened half loaded (Library all black): now it waits up to 25 s.
import { createSignal, onCleanup, onMount, Show } from "solid-js";
import { ipc } from "../ipc";
import { coverUrl } from "../lib/images";
import { preloadMainViews } from "../routes";
import { LIBRARY_PARTS, library, libraryParts, libraryReady } from "../stores/library";
import { settings } from "../stores/settings";

const MIN_MS = 1300;
const MAX_MS = 25_000;
const FADE_MS = 450;

/** Loads the first covers the home screen shows, so it opens complete;
 *  `onEach` runs with the share loaded (0–1). */
async function preloadCovers(onEach: (share: number) => void): Promise<void> {
  // The quick access tiles: playlists played last (T5.46), then pinned ones.
  const played = await ipc.libRecentPlaylists(12).catch(() => [] as string[]);
  const byId = new Map(library.playlists.map((p) => [p.id, p]));
  const urls = [...played.map((id) => byId.get(id)), ...library.playlists.filter((p) => p.pinned)]
    .filter((p) => !!p)
    .slice(0, 12)
    .map((p) => coverUrl(p.cover_path) ?? p.thumb_url)
    .filter((u): u is string => !!u);
  if (urls.length === 0) onEach(1);
  let loaded = 0;
  return Promise.all(
    urls.map(
      (u) =>
        new Promise<void>((resolve) => {
          const img = new Image();
          img.onload = img.onerror = () => {
            loaded += 1;
            onEach(loaded / urls.length);
            resolve();
          };
          img.src = u;
        }),
    ),
  ).then(() => undefined);
}

/** `hold`: something still covers it (nothing does since the studio intro
 * was removed). Loading goes on meanwhile, but the minimum and maximum times
 * only count once it's uncovered. */
export default function Splash(p: { hold?: boolean }) {
  const [phase, setPhase] = createSignal<"on" | "fading" | "off">("on");
  // Weights of the steps, out of 100.
  const [views, setViews] = createSignal(false);
  const [fonts, setFonts] = createSignal(false);
  const [covers, setCovers] = createSignal(0);
  const percent = () =>
    Math.min(
      100,
      Math.floor(
        (settings.value ? 10 : 0) +
          (libraryParts() / LIBRARY_PARTS) * 45 +
          (views() ? 15 : 0) +
          (fonts() ? 10 : 0) +
          covers() * 20,
      ),
    );
  onMount(() => {
    void preloadMainViews()
      .catch(() => undefined)
      .finally(() => setViews(true));
    let started = performance.now();
    let done = false;
    const finish = () => {
      if (done) return;
      done = true;
      setPhase("fading");
      setTimeout(() => setPhase("off"), FADE_MS);
    };
    let assets = false;
    let assetsStarted = false;
    const check = setInterval(() => {
      if (p.hold) started = performance.now();
      const elapsed = performance.now() - started;
      // Once the library is in, fetch fonts and covers (only once).
      if (libraryReady() && !assetsStarted) {
        assetsStarted = true;
        void Promise.all([
          (document.fonts?.ready ?? Promise.resolve()).finally(() => setFonts(true)),
          preloadCovers(setCovers),
        ]).then(() => {
          assets = true;
        });
      }
      const ready = !!settings.value && libraryReady() && assets && views();
      if (!p.hold && ((ready && elapsed >= MIN_MS) || elapsed >= MAX_MS)) {
        clearInterval(check);
        finish();
      }
    }, 100);
    onCleanup(() => clearInterval(check));
  });
  return (
    <Show when={phase() !== "off"}>
      <div data-ui="splash" data-phase={phase()} aria-hidden="true">
        <div data-ui="splash-logo">
          <svg viewBox="0 0 120 120" width="120" height="120" role="img" aria-label="Sonora">
            <g data-ui="splash-disc">
              <circle cx="60" cy="60" r="54" fill="currentColor" opacity="0.12" />
              <circle
                cx="60"
                cy="60"
                r="42"
                fill="none"
                stroke="currentColor"
                opacity="0.25"
                stroke-width="1.5"
              />
              <circle
                cx="60"
                cy="60"
                r="32"
                fill="none"
                stroke="currentColor"
                opacity="0.2"
                stroke-width="1.5"
              />
              <path
                d="M60 6 A54 54 0 0 1 114 60"
                fill="none"
                stroke="var(--accent)"
                stroke-width="4"
                stroke-linecap="round"
              />
              <circle cx="60" cy="60" r="7" fill="var(--accent)" />
            </g>
          </svg>
          <div data-ui="splash-bars">
            <span />
            <span />
            <span />
            <span />
            <span />
          </div>
        </div>
        <p data-ui="splash-name">Sonora</p>
        <div data-ui="splash-progress">
          <div data-ui="splash-track">
            <div data-ui="splash-fill" style={{ width: `${percent()}%` }} />
          </div>
          <span data-ui="splash-percent">{percent()} %</span>
        </div>
      </div>
    </Show>
  );
}
