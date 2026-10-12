// Start screen (T5.33, T5.39): Sonora's animated logo while the essentials
// load — settings, the library, the theme's fonts and the covers of the home
// tiles — then a fade into the app. Shown at least a moment, at most a few
// seconds even if something is slow.
import { createSignal, onCleanup, onMount, Show } from "solid-js";
import { ipc } from "../ipc";
import { coverUrl } from "../lib/images";
import { library, libraryReady } from "../stores/library";
import { settings } from "../stores/settings";

const MIN_MS = 1300;
const MAX_MS = 8000;
const FADE_MS = 450;

/** Loads the first covers the home screen shows, so it opens complete. */
async function preloadCovers(): Promise<void> {
  // The quick access tiles: playlists played last (T5.46), then pinned ones.
  const played = await ipc.libRecentPlaylists(12).catch(() => [] as string[]);
  const byId = new Map(library.playlists.map((p) => [p.id, p]));
  const urls = [...played.map((id) => byId.get(id)), ...library.playlists.filter((p) => p.pinned)]
    .filter((p) => !!p)
    .slice(0, 12)
    .map((p) => coverUrl(p.cover_path) ?? p.thumb_url)
    .filter((u): u is string => !!u);
  return Promise.all(
    urls.map(
      (u) =>
        new Promise<void>((resolve) => {
          const img = new Image();
          img.onload = () => resolve();
          img.onerror = () => resolve();
          img.src = u;
        }),
    ),
  ).then(() => undefined);
}

/** `hold`: the intro still plays on top. Loading goes on meanwhile, but the
 * minimum and maximum times only count once the intro is gone. */
export default function Splash(p: { hold?: boolean }) {
  const [phase, setPhase] = createSignal<"on" | "fading" | "off">("on");
  onMount(() => {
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
        void Promise.all([document.fonts?.ready ?? Promise.resolve(), preloadCovers()]).then(() => {
          assets = true;
        });
      }
      const ready = !!settings.value && libraryReady() && assets;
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
      </div>
    </Show>
  );
}
