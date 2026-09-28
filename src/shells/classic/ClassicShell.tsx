import { type JSX, lazy, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../../i18n";
import { paletteColors } from "../../stores/palette";
import { player } from "../../stores/player";
import { settings } from "../../stores/settings";
import { activeTheme, slot } from "../../themes/registry";
import "./classic.css";

// Only the text variant (Terminal) loads these.
const CommandLine = lazy(() => import("../../components/CommandLine"));
const BootSequence = lazy(() => import("../../components/BootSequence"));

export interface ShellProps {
  nav: JSX.Element;
  children: JSX.Element;
  player: JSX.Element;
  panel?: JSX.Element;
  toasts?: JSX.Element;
}

/** Layout variants chosen by the theme's `shellOptions`. */
function variant(): "reduced" | "text" | undefined {
  const opts = activeTheme()?.manifest.shellOptions;
  if (opts?.reduced) return "reduced";
  if (opts?.text) return "text";
  return undefined;
}

/** Sidebar left, content center, optional right panel, player bar at the bottom. */
export default function ClassicShell(props: ShellProps) {
  return (
    <div data-shell="classic" data-variant={variant()}>
      <Dynamic
        component={slot("DesktopBackdrop")}
        slowed={(settings.value?.playback.speed ?? 1) < 1}
        coverUrl={player.value?.current?.track.thumbnail?.url ?? null}
        colors={paletteColors()}
      />
      <nav data-region="nav" aria-label={t("nav.main")}>
        {props.nav}
      </nav>
      <main data-region="content" data-scroll>
        {props.children}
      </main>
      <Show when={props.panel}>
        <aside data-region="panel">{props.panel}</aside>
      </Show>
      <section data-region="player" aria-label={t("player.region")}>
        {props.player}
        <Show when={variant() === "text"}>
          <CommandLine />
        </Show>
      </section>
      <div data-region="toasts" aria-live="polite">
        {props.toasts}
      </div>
      <Show when={variant() === "text"}>
        <BootSequence />
      </Show>
    </div>
  );
}
