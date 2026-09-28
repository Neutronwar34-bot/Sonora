// Player controls region, composed from slots so themes can restyle each part.
import { A } from "@solidjs/router";
import { createEffect, createSignal, on, onCleanup, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { useLevels } from "../hooks/levels";
import { t } from "../i18n";
import { ipc } from "../ipc";
import { artistNames } from "../lib/format";
import { likedIds, toggleLiked } from "../stores/library";
import { interpolatedPosition, player, playerActions, position } from "../stores/player";
import { settings, updateSettings } from "../stores/settings";
import { openContextMenu, rightPanel, togglePanel } from "../stores/ui";
import { activeTheme, slot } from "../themes/registry";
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

const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2];

/** Speed of the "slowed" vapor mode (pitch follows, like the genre). */
const VAPOR_SPEED = 0.8;

/** Vaporwave's switch: slowed playback through the engine's resampler. */
function VaporMode() {
  const on = () => (settings.value?.playback.speed ?? 1) === VAPOR_SPEED;
  const toggle = () => {
    const playback = settings.value?.playback;
    if (playback) void updateSettings({ playback: { ...playback, speed: on() ? 1 : VAPOR_SPEED } });
  };
  return (
    <button
      type="button"
      data-ui="vapor-mode"
      aria-pressed={on()}
      aria-label={t("vapor.mode")}
      title={t("vapor.mode")}
      onClick={toggle}
    >
      <span aria-hidden="true">Ｖａｐｏｒ</span>
    </button>
  );
}

/** Mounted only for themes that show levels, so nobody else pays for the stream. */
function Levels() {
  const levels = useLevels();
  return <Dynamic component={slot("LevelMeter")} l={levels().l ?? 0} r={levels().r ?? 0} />;
}

function remaining(endsAt: number | null): string {
  if (endsAt == null) return "";
  const min = Math.max(0, Math.ceil((endsAt - Date.now()) / 60_000));
  return `${min} min`;
}

/** Speed and sleep timer, in one menu. */
function openPlayerMenu(e: MouseEvent) {
  const speed = settings.value?.playback.speed ?? 1;
  const setSpeed = (v: number) => {
    const playback = settings.value?.playback;
    if (playback) void updateSettings({ playback: { ...playback, speed: v } });
  };
  const timer = player.value?.sleep_timer;
  openContextMenu(e, [
    ...SPEEDS.map((v) => ({
      id: `speed-${v}`,
      label: `${v === speed ? "✓ " : ""}${t("player.speed", { speed: v })}`,
      run: () => setSpeed(v),
    })),
    ...[15, 30, 45, 60].map((m) => ({
      id: `sleep-${m}`,
      label: t("sleep.inMinutes", { n: m }),
      run: () => void ipc.playerSetSleepTimer(m, false),
    })),
    {
      id: "sleep-end",
      label: t("sleep.endOfTrack"),
      run: () => void ipc.playerSetSleepTimer(null, true),
    },
    {
      id: "sleep-off",
      label: t("sleep.cancel"),
      disabled: !timer,
      run: () => void ipc.playerSetSleepTimer(null, false),
    },
    { id: "mini", label: t("mini.open"), run: () => void ipc.miniPlayerToggle() },
  ]);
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
              {/* Keyed on the track: a new block per song lets themes animate the change. */}
              <Show when={tr().video_id} keyed>
                <div data-ui="mini-meta">
                  <A href="/now-playing" data-ui="mini-title">
                    {tr().title}
                  </A>
                  <span data-ui="mini-artists">{artistNames(tr())}</span>
                </div>
              </Show>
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
        <Show when={activeTheme()?.manifest.features?.includes("vaporMode")}>
          <VaporMode />
        </Show>
        {/* The console shell shows levels in its deck instead. */}
        <Show
          when={activeTheme()?.manifest.wantsLevels && activeTheme()?.manifest.shell !== "console"}
        >
          <Levels />
        </Show>
        <Show when={state()?.sleep_timer}>
          {(timer) => (
            <span data-ui="sleep-indicator" title={t("sleep.active")}>
              <Icon name="moon" size={16} title={t("sleep.active")} />
              {timer().end_of_track ? t("sleep.endShort") : remaining(timer().ends_at_ms)}
            </span>
          )}
        </Show>
        <button
          type="button"
          data-ui="icon-button"
          aria-label={t("player.more")}
          title={t("player.more")}
          onClick={(e) => openPlayerMenu(e)}
        >
          <Icon name="more" />
        </button>
        <button
          type="button"
          data-ui="icon-button"
          aria-pressed={rightPanel() === "equalizer"}
          aria-label={t("eq.title")}
          title={t("eq.title")}
          onClick={() => togglePanel("equalizer")}
        >
          <Icon name="eq" />
        </button>
        <button
          type="button"
          data-ui="icon-button"
          aria-pressed={rightPanel() === "lyrics"}
          aria-label={t("lyrics.title")}
          title={t("lyrics.title")}
          onClick={() => togglePanel("lyrics")}
        >
          <Icon name="lyrics" />
        </button>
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
