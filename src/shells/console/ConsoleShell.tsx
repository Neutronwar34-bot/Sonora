// Console shell: the app as a piece of hardware. The chassis on top holds the
// deck (record player, display, meters) and the player strip; everything else
// lives in a drawer below that can slide up over the deck.
import { createSignal, lazy, Show } from "solid-js";
import { t } from "../../i18n";
import type { ShellProps } from "../classic/ClassicShell";
import "./console.css";

const ConsoleDeck = lazy(() => import("../../components/ConsoleDeck"));

/** Drawer state for the session (kept across theme switches). */
const [raised, setRaised] = createSignal(false);

export default function ConsoleShell(props: ShellProps) {
  return (
    <div data-shell="console" data-drawer={raised() ? "raised" : "lowered"}>
      <section data-region="player" aria-label={t("player.region")}>
        <ConsoleDeck compact={raised()} />
        {props.player}
      </section>
      <div data-region="drawer">
        <button
          type="button"
          data-ui="drawer-handle"
          aria-expanded={raised()}
          onClick={() => setRaised((r) => !r)}
        >
          {raised() ? t("console.lowerDrawer") : t("console.raiseDrawer")}
        </button>
        <nav data-region="nav" aria-label={t("nav.main")}>
          {props.nav}
        </nav>
        <main data-region="content" data-scroll>
          {props.children}
        </main>
        <Show when={props.panel}>
          <aside data-region="panel">{props.panel}</aside>
        </Show>
      </div>
      <div data-region="toasts" aria-live="polite">
        {props.toasts}
      </div>
    </div>
  );
}
