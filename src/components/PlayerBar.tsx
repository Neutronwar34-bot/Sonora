// Player controls region, composed from slots so themes can restyle each part.
import { A } from "@solidjs/router";
import { createEffect, createSignal, on, onCleanup, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { artistNames } from "../lib/format";
import { likedIds, toggleLiked } from "../stores/library";
import { interpolatedPosition, player, playerActions, position } from "../stores/player";
import { rightPanel, togglePanel } from "../stores/ui";
import { slot } from "../themes/registry";
import { Icon } from "./Icon";

/** Smoothly advancing position, only while playing and the window is visible. */
export function useSmoothPosition() {
  const [ms, setMs] = createSignal(interpolatedPosition());
  let raf = 0;
  const tick = () => {
    setMs(interpolatedPosition());
    const keepGoing = player.value?.status === "playing" && !document.hidden;
    raf = keepGoing ? requestAnimationFrame(tick) : 0;
  };
  const kick = () => {
    if (!raf) raf = requestAnimationFrame(tick);
  };
  // Every position update or status change re-arms the loop (it stops itself when paused).
  createEffect(on([position, () => player.value?.status], kick));
  onMount(() => document.addEventListener("visibilitychange", kick));
  onCleanup(() => {
    cancelAnimationFrame(raf);
    document.removeEventListener("visibilitychange", kick);
  });
  return ms;
}

export default function PlayerBar() {
  const pos = useSmoothPosition();
  const state = () => player.value;
  const current = () => state()?.current?.track;
  const playing = () => state()?.status === "playing";

  return (
    <div data-ui="player-bar">
      <div data-ui="now-playing-mini">
        <Show when={current()} fallback={<span data-ui="player-empty">{t("player.nothing")}</span>}>
          {(tr) => (
            <>
              <Dynamic
                component={slot("CoverArt")}
                url={tr().thumbnail?.url ?? null}
                size={56}
                alt=""
              />
              <div data-ui="mini-meta">
                <A href="/now-playing" data-ui="mini-title">
                  {tr().title}
                </A>
                <span data-ui="mini-artists">{artistNames(tr())}</span>
              </div>
              <Dynamic
                component={slot("LikeButton")}
                liked={likedIds().has(tr().video_id)}
                onToggle={() => void toggleLiked(tr())}
              />
            </>
          )}
        </Show>
      </div>

      <div data-ui="player-center">
        <div data-ui="player-buttons">
          <Dynamic
            component={slot("ShuffleButton")}
            active={state()?.shuffle ?? false}
            onToggle={playerActions.toggleShuffle}
          />
          <Dynamic
            component={slot("TransportControls")}
            playing={playing()}
            canPrevious={!!current()}
            canNext={state()?.has_next ?? false}
            onToggle={playerActions.toggle}
            onPrevious={playerActions.previous}
            onNext={playerActions.next}
          />
          <Dynamic
            component={slot("RepeatButton")}
            mode={state()?.repeat ?? "off"}
            onCycle={playerActions.cycleRepeat}
          />
        </div>
        <Dynamic
          component={slot("ProgressBar")}
          positionMs={pos()}
          durationMs={position().durMs || state()?.duration_ms || current()?.duration_ms || 0}
          bufferedMs={0}
          onSeek={playerActions.seek}
        />
      </div>

      <div data-ui="player-right">
        <button
          type="button"
          data-ui="icon-button"
          aria-pressed={rightPanel() === "queue"}
          aria-label={t("queue.title")}
          onClick={() => togglePanel("queue")}
        >
          <Icon name="queue" />
        </button>
        <Dynamic
          component={slot("VolumeControl")}
          volume={state()?.volume ?? 0.8}
          muted={state()?.muted ?? false}
          onVolume={playerActions.setVolume}
          onMute={playerActions.toggleMute}
        />
      </div>
    </div>
  );
}
