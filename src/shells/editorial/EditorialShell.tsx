// Editorial shell: a visible grid — brand and search across the top, the
// navigation column on the left, content on the right and the player spanning
// the bottom (docs/themes/02-brutal.md, "Layout").
import { useNavigate, useSearchParams } from "@solidjs/router";
import { createSignal, Show } from "solid-js";
import { t } from "../../i18n";
import type { ShellProps } from "../classic/ClassicShell";
import "./editorial.css";

function TopSearch() {
  const navigate = useNavigate();
  const [params] = useSearchParams<{ q?: string }>();
  const [text, setText] = createSignal(params.q ?? "");
  return (
    <form
      data-ui="top-search"
      aria-label={t("nav.search")}
      onSubmit={(e) => {
        e.preventDefault();
        const q = text().trim();
        if (q) navigate(`/search?q=${encodeURIComponent(q)}`);
      }}
    >
      <label for="editorial-search" data-ui="top-search-label">
        {t("nav.search")}
      </label>
      <input
        id="editorial-search"
        data-ui="input"
        type="search"
        value={text()}
        onInput={(e) => setText(e.currentTarget.value)}
      />
      <button type="submit" data-ui="button" aria-label={t("nav.search")}>
        →
      </button>
    </form>
  );
}

export default function EditorialShell(props: ShellProps) {
  return (
    <div data-shell="editorial" data-panel={props.panel ? "open" : undefined}>
      <div data-region="brand">
        <span data-ui="brand">SONORA</span>
      </div>
      <div data-region="top">
        <TopSearch />
      </div>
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
