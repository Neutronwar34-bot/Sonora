// Studio intro (T5.39): Mamut's video, faded in, played once at start, then
// a slow fade out before Sonora's loading screen. Horizontal on wide screens,
// vertical on phones. A tap skips it; if the video can't play it is skipped.
import { createSignal, onCleanup, onMount, Show } from "solid-js";
import { isAndroid } from "../lib/platform";

const FADE_IN_MS = 600;
const FADE_OUT_MS = 1400;
/** Never block the start longer than this, even if the video stalls. */
const MAX_MS = 9000;

export default function IntroVideo(p: { onDone: () => void }) {
  // The phone always gets the vertical one: at startup the WebView may not
  // have its size yet (0 × 0 read as landscape).
  const portrait =
    isAndroid ||
    window.matchMedia?.("(orientation: portrait)").matches ||
    window.screen.height > window.screen.width;
  const src = portrait ? "/intro/mamut-vertical.mp4" : "/intro/mamut-horizontal.mp4";
  const [phase, setPhase] = createSignal<"in" | "playing" | "out" | "off">("in");
  let video: HTMLVideoElement | undefined;
  let finished = false;

  const finish = () => {
    if (finished) return;
    finished = true;
    setPhase("out");
    setTimeout(() => {
      setPhase("off");
      p.onDone();
    }, FADE_OUT_MS);
  };

  onMount(() => {
    const guard = setTimeout(finish, MAX_MS);
    onCleanup(() => clearTimeout(guard));
    requestAnimationFrame(() => setPhase("playing"));
    void video?.play().catch(finish);
  });

  return (
    <Show when={phase() !== "off"}>
      <div
        data-ui="intro"
        data-phase={phase()}
        style={{ "--intro-in": `${FADE_IN_MS}ms`, "--intro-out": `${FADE_OUT_MS}ms` }}
        aria-hidden="true"
        onClick={finish}
      >
        <video
          ref={video}
          src={src}
          muted
          playsinline
          autoplay
          preload="auto"
          onEnded={finish}
          onError={finish}
        />
      </div>
    </Show>
  );
}
