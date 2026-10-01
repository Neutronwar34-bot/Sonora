// Touch layout (docs/tasks/fase-4-android.md, T4.7): content on top, a mini
// player above a bottom navigation, and panels and menus as bottom sheets.
// Used on Android and in narrow windows; every theme keeps its tokens.
import { A, useLocation, useNavigate } from "@solidjs/router";
import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { Icon } from "../../components/Icon";
import { ConnectWhere } from "../../components/PlayerBar";
import { type MessageKey, t } from "../../i18n";
import { artistNames } from "../../lib/format";
import { watchInsets } from "../../lib/insets";
import { NAV_ITEMS } from "../../routes";
import { activeRemote, remoteActions, remotePosition } from "../../stores/connect";
import { likedIds, toggleLiked } from "../../stores/library";
import { paletteColors } from "../../stores/palette";
import { player, playerActions, position } from "../../stores/player";
import { settings } from "../../stores/settings";
import { closePanel } from "../../stores/ui";
import { slot } from "../../themes/registry";
import type { ShellProps } from "../classic/ClassicShell";
import "./mobile.css";

/** Bottom tabs; the rest of the sections are under "More". */
const TABS = ["/", "/search", "/library", "/friends"] as const;

function MiniPlayer() {
  const navigate = useNavigate();
  const remote = () => activeRemote();
  const track = () => remote()?.track ?? player.value?.current?.track ?? null;
  const playing = () => {
    const r = remote();
    return r ? r.playing : player.value?.status === "playing";
  };
  const progress = () => {
    const r = remote();
    if (r) return r.duration_ms > 0 ? Math.min(1, remotePosition(r) / r.duration_ms) : 0;
    const p = position();
    return p.durMs > 0 ? Math.min(1, p.ms / p.durMs) : 0;
  };
  const toggle = () => {
    const r = remote();
    return r ? remoteActions(r).toggle() : playerActions.toggle();
  };
  const next = () => {
    const r = remote();
    return r ? remoteActions(r).next() : playerActions.next();
  };
  return (
    <Show when={track()}>
      {(tr) => (
        <div data-ui="mobile-player">
          <div data-ui="mobile-progress" style={{ transform: `scaleX(${progress()})` }} />
          <button
            type="button"
            data-ui="mobile-player-info"
            onClick={() => navigate("/now-playing")}
            aria-label={t("nav.nowPlaying")}
          >
            <Dynamic
              component={slot("CoverArt")}
              url={tr().thumbnail?.url ?? null}
              size={48}
              alt=""
            />
            <span data-ui="title-stack">
              <span data-ui="track-title">{tr().title}</span>
              <span data-ui="track-artists">{artistNames(tr())}</span>
              <ConnectWhere text />
            </span>
          </button>
          <Dynamic
            component={slot("LikeButton")}
            liked={likedIds().has(tr().video_id)}
            onToggle={() => void toggleLiked(tr())}
          />
          <button
            type="button"
            data-ui="icon-button"
            aria-label={t(playing() ? "player.pause" : "player.play")}
            onClick={() => void toggle()}
          >
            <Icon name={playing() ? "pause" : "play"} size={26} />
          </button>
          <button
            type="button"
            data-ui="icon-button"
            aria-label={t("player.next")}
            disabled={!(remote()?.has_next ?? player.value?.has_next)}
            onClick={() => void next()}
          >
            <Icon name="next" size={22} />
          </button>
        </div>
      )}
    </Show>
  );
}

export default function MobileShell(props: ShellProps) {
  const location = useLocation();
  const [more, setMore] = createSignal(false);
  const tabs = () => NAV_ITEMS.filter((n) => (TABS as readonly string[]).includes(n.href));
  const rest = () => NAV_ITEMS.filter((n) => !(TABS as readonly string[]).includes(n.href));
  const active = (href: string) =>
    href === "/" ? location.pathname === "/" : location.pathname.startsWith(href);
  // Menus and sheets are portaled: mark the document for their mobile styles.
  onMount(() => document.documentElement.setAttribute("data-mobile", ""));
  onCleanup(watchInsets());
  onCleanup(() => document.documentElement.removeAttribute("data-mobile"));
  return (
    <div data-shell="mobile">
      <Dynamic
        component={slot("DesktopBackdrop")}
        slowed={(settings.value?.playback.speed ?? 1) < 1}
        coverUrl={player.value?.current?.track.thumbnail?.url ?? null}
        colors={paletteColors()}
      />
      <main data-region="content" data-scroll>
        {props.children}
      </main>
      <Show when={props.panel}>
        <div data-ui="sheet-backdrop" onClick={() => closePanel()} aria-hidden="true" />
        <aside data-region="panel" data-ui="sheet">
          <button
            type="button"
            data-ui="sheet-close"
            aria-label={t("common.close")}
            onClick={() => closePanel()}
          >
            <Icon name="close" size={20} />
          </button>
          {props.panel}
        </aside>
      </Show>
      <section data-region="player" aria-label={t("player.region")}>
        <MiniPlayer />
      </section>
      <nav data-region="nav" data-ui="tabbar" aria-label={t("nav.main")}>
        <For each={tabs()}>
          {(n) => (
            <A href={n.href} data-ui="tab" aria-current={active(n.href) ? "page" : undefined}>
              <Icon name={n.icon} size={22} />
              <span>{t(n.key as MessageKey)}</span>
            </A>
          )}
        </For>
        <button
          type="button"
          data-ui="tab"
          aria-expanded={more()}
          aria-current={rest().some((n) => active(n.href)) ? "page" : undefined}
          onClick={() => setMore(!more())}
        >
          <Icon name="more" size={22} />
          <span>{t("nav.more")}</span>
        </button>
      </nav>
      <Show when={more()}>
        <div data-ui="sheet-backdrop" onClick={() => setMore(false)} aria-hidden="true" />
        <div data-ui="sheet" role="dialog" aria-label={t("nav.more")}>
          <ul data-ui="more-list">
            <For each={rest()}>
              {(n) => (
                <li>
                  <A href={n.href} onClick={() => setMore(false)} data-ui="more-item">
                    <Icon name={n.icon} size={20} />
                    <span>{t(n.key as MessageKey)}</span>
                  </A>
                </li>
              )}
            </For>
          </ul>
        </div>
      </Show>
      <div data-region="toasts" aria-live="polite">
        {props.toasts}
      </div>
    </div>
  );
}
