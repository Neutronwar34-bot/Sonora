// Video mode: a muted <video> in place of the cover, following the audio
// engine's position (the engine keeps playing the sound). Songs use their
// music video when YouTube Music has a close match.
import { createEffect, createResource, createSignal, on, onCleanup, Show } from "solid-js";
import { t } from "../i18n";
import { ipc, type Track } from "../ipc";
import { videoUrl } from "../lib/images";
import { syncStep } from "../lib/videoSync";
import { interpolatedPosition, player } from "../stores/player";
import { settings } from "../stores/settings";

const sources = new Map<string, string | null>();

async function sourceFor(track: Track): Promise<string | null> {
  const known = sources.get(track.video_id);
  if (known !== undefined) return known;
  const id = await ipc.videoSource(track).catch(() => null);
  sources.set(track.video_id, id);
  return id;
}

export default function VideoPane(p: { track: Track; fallback: () => unknown }) {
  let video: HTMLVideoElement | undefined;
  const [failed, setFailed] = createSignal(false);
  const [source] = createResource(() => p.track, sourceFor);
  const height = () => settings.value?.playback.video_max_height ?? 720;
  const speed = () => settings.value?.playback.speed ?? 1;
  const playing = () => player.value?.status === "playing";

  createEffect(
    on(
      () => p.track.video_id,
      () => setFailed(false),
    ),
  );

  // Follow play/pause and correct drift four times a second.
  const tick = () => {
    if (!video || video.readyState < 2) return;
    if (document.hidden) {
      if (!video.paused) video.pause();
      return;
    }
    if (playing() && video.paused) void video.play().catch(() => undefined);
    if (!playing() && !video.paused) video.pause();
    const step = syncStep(video.currentTime * 1000, interpolatedPosition(), speed());
    // Never seek again while the last seek is still buffering.
    if (step.seekTo !== undefined && !video.seeking && video.readyState >= 3) {
      video.currentTime = step.seekTo;
    }
    if (video.playbackRate !== step.playbackRate) video.playbackRate = step.playbackRate;
  };
  const timer = setInterval(tick, 250);
  onCleanup(() => clearInterval(timer));

  return (
    <Show
      when={!failed() && source()}
      fallback={
        <>
          {p.fallback() as never}
          <Show when={!source.loading && (failed() || source() === null)}>
            <p data-ui="video-note" role="status">
              {t("video.unavailable")}
            </p>
          </Show>
        </>
      }
    >
      {(id) => (
        <video
          ref={video}
          data-ui="video"
          src={videoUrl(id(), height())}
          muted
          playsinline
          preload="auto"
          aria-label={t("video.label", { title: p.track.title })}
          onLoadedData={tick}
          onError={() => setFailed(true)}
        />
      )}
    </Show>
  );
}
