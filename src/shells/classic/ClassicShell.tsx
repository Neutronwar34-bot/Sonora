import { type JSX, Show } from "solid-js";
import { t } from "../../i18n";
import { activeTheme } from "../../themes/registry";
import "./classic.css";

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
      </section>
      <div data-region="toasts" aria-live="polite">
        {props.toasts}
      </div>
    </div>
  );
}
