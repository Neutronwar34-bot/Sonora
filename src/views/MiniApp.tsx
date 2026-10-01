// Mini player (docs/specs/ui-shell-and-views.md): a second window without
// borders, always on top. It shares the player through the same events as
// the main window and follows its theme and language.
import { createEffect, on, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { Icon } from "../components/Icon";
import { useSmoothPosition } from "../components/PlayerBar";
import { type LanguagePref, setLanguage, t } from "../i18n";
import { ipc } from "../ipc";
import { toTrackView } from "../lib/format";
import { likedIds, loadLibrary, toggleLiked } from "../stores/library";
import { loadPlayer, player, playerActions, position } from "../stores/player";
import { loadSettings, settings } from "../stores/settings";
import { activeTheme, applyTheme, slot } from "../themes/registry";

export default function MiniApp() {
  const state = () => player.value;
  const track = () => {
    const tr = state()?.current?.track;
    return tr ? toTrackView(tr, { liked: likedIds().has(tr.video_id) }) : null;
  };
  const pos = useSmoothPosition();

  onMount(() => {
    void Promise.all([loadSettings(), loadPlayer(), loadLibrary()]).finally(
      () => void ipc.appReady(),
    );
  });
  createEffect(
    on(
      () => settings.value?.appearance.theme,
      (theme) => {
        if (theme && theme !== activeTheme()?.manifest.id) void applyTheme(theme);
      },
    ),
  );
  createEffect(
    on(
      () => settings.value?.appearance.language,
      (language?: LanguagePref) => {
        if (language) void setLanguage(language);
      },
    ),
  );

  return (
    <div data-ui="mini-root" data-tauri-drag-region>
      <Dynamic
        component={slot("MiniPlayer")}
        track={track()}
        playing={state()?.status === "playing"}
        onToggle={() => void playerActions.toggle()}
      >
        <Dynamic
          component={slot("TransportControls")}
          playing={state()?.status === "playing"}
          canPrevious
          canNext={state()?.has_next ?? false}
          onToggle={playerActions.toggle}
          onPrevious={playerActions.previous}
          onNext={playerActions.next}
        />
        <Dynamic
          component={slot("ProgressBar")}
          positionMs={pos()}
          durationMs={position().durMs || state()?.duration_ms || 0}
          bufferedMs={0}
          onSeek={playerActions.seek}
        />
      </Dynamic>
      <div data-ui="mini-actions">
        <button
          type="button"
          data-ui="icon-button"
          aria-label={t("mini.close")}
          title={t("mini.close")}
          onClick={() => void ipc.miniPlayerToggle()}
        >
          <Icon name="close" size={16} />
        </button>
        <Show when={state()?.current?.track}>
          {(tr) => (
            <Dynamic
              component={slot("LikeButton")}
              liked={likedIds().has(tr().video_id)}
              onToggle={() => void toggleLiked(tr())}
            />
          )}
        </Show>
      </div>
    </div>
  );
}
