import { type JSX, Show } from "solid-js";
import { t } from "../../i18n";
import "./classic.css";

export interface ShellProps {
  nav: JSX.Element;
  children: JSX.Element;
  player: JSX.Element;
  panel?: JSX.Element;
  toasts?: JSX.Element;
}

/** Sidebar left, content center, optional right panel, player bar at the bottom. */
export default function ClassicShell(props: ShellProps) {
  return (
    <div data-shell="classic">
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
