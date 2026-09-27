// The console shell's deck: record player, display and level meters, drawn by
// the theme's `Turntable`, `DeckDisplay` and `LevelMeter` slots.
import { Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { useLevels } from "../hooks/levels";
import { artistNames } from "../lib/format";
import { player, position } from "../stores/player";
import { activeTheme, slot } from "../themes/registry";
import { useSmoothPosition } from "./PlayerBar";

function Meters() {
  const levels = useLevels();
  return <Dynamic component={slot("LevelMeter")} l={levels().l ?? 0} r={levels().r ?? 0} />;
}

/** `compact`: only the display (the drawer is raised over the deck). */
export default function ConsoleDeck(props: { compact?: boolean }) {
  const pos = useSmoothPosition();
  const current = () => player.value?.current?.track;
  const duration = () =>
    position().durMs || player.value?.duration_ms || current()?.duration_ms || 0;
  const playing = () => player.value?.status === "playing";
  return (
    <div data-ui="deck" data-compact={props.compact || undefined}>
      <Show when={!props.compact}>
        <Dynamic
          component={slot("Turntable")}
          coverUrl={current()?.thumbnail?.url ?? null}
          trackId={current()?.video_id ?? null}
          playing={playing()}
          progress={duration() ? Math.min(1, pos() / duration()) : 0}
        />
      </Show>
      <div data-ui="deck-panel">
        <Dynamic
          component={slot("DeckDisplay")}
          positionMs={pos()}
          durationMs={duration()}
          title={current()?.title ?? null}
          artists={
            current() ? artistNames(current() as NonNullable<ReturnType<typeof current>>) : ""
          }
          volume={Math.round((player.value?.muted ? 0 : (player.value?.volume ?? 0.8)) * 100)}
          playing={playing()}
        />
        <Show when={!props.compact && activeTheme()?.manifest.wantsLevels}>
          <Meters />
        </Show>
      </div>
    </div>
  );
}
