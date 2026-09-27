// Terminal theme boot screen: a few system-style lines with real data (tracks
// indexed and how long the count took, yt-dlp version, audio device, cache
// size). Once per session, about 400 ms, skipped by any key or click and
// never shown with reduced motion.
import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { t } from "../i18n";
import { ipc } from "../ipc";

let shown = false;

const LINE_MS = 65;
const HOLD_MS = 700;

function bytes(n: number): string {
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  if (n < 1024 * 1024 * 1024) return `${Math.round(n / (1024 * 1024))} MB`;
  return `${(n / (1024 * 1024 * 1024)).toFixed(1)} GB`;
}

async function bootLines(): Promise<string[]> {
  const started = performance.now();
  const count = ipc
    .libTracksCount({ artist_id: null, album_id: null, text: null })
    .then((n) => [n, Math.round(performance.now() - started)] as const)
    .catch(() => null);
  const [tracks, tools, devices, cache] = await Promise.all([
    count,
    ipc.toolsStatus().catch(() => null),
    ipc.audioOutputDevices().catch(() => []),
    ipc.cacheUsage().catch(() => null),
  ]);
  const device = devices.find((d) => d.is_default) ?? devices[0];
  const cacheTotal = cache
    ? cache.audio_bytes + cache.image_bytes + cache.download_bytes + cache.database_bytes
    : null;
  return [
    t("term.boot.start"),
    tracks
      ? t("term.boot.library", { count: tracks[0], ms: tracks[1] })
      : t("term.boot.libraryFailed"),
    tools?.yt_dlp.version
      ? t("term.boot.ytdlp", { version: tools.yt_dlp.version })
      : t("term.boot.ytdlpMissing"),
    t("term.boot.audio", { device: device?.name ?? "—" }),
    cacheTotal == null
      ? t("term.boot.cacheUnknown")
      : t("term.boot.cache", { size: bytes(cacheTotal) }),
    t("term.boot.ready"),
  ];
}

export default function BootSequence() {
  const reduced = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
  const [lines, setLines] = createSignal<string[]>([]);
  const [visible, setVisible] = createSignal(!shown && !reduced);
  const timers: ReturnType<typeof setTimeout>[] = [];
  const skip = () => setVisible(false);

  onMount(() => {
    if (!visible()) return;
    shown = true;
    window.addEventListener("keydown", skip, { capture: true, once: true });
    window.addEventListener("pointerdown", skip, { capture: true, once: true });
    void bootLines().then((all) => {
      all.forEach((_, i) => {
        timers.push(setTimeout(() => setLines(all.slice(0, i + 1)), i * LINE_MS));
      });
      timers.push(setTimeout(skip, all.length * LINE_MS + HOLD_MS));
    });
  });
  onCleanup(() => {
    for (const id of timers) clearTimeout(id);
    window.removeEventListener("keydown", skip, { capture: true });
    window.removeEventListener("pointerdown", skip, { capture: true });
  });

  return (
    <Show when={visible()}>
      <div data-ui="boot" role="status" aria-label={t("term.boot.label")}>
        <For each={lines()}>{(line) => <p>{line}</p>}</For>
        <p data-ui="boot-hint">{t("term.boot.skip")}</p>
      </div>
    </Show>
  );
}
