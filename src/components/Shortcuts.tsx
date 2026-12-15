// Installs the in-app keyboard shortcuts (one window listener for the app).
import { useLocation, useNavigate } from "@solidjs/router";
import { createMemo, onCleanup, onMount } from "solid-js";
import { actionFor, resolveShortcuts, type ShortcutAction } from "../hooks/shortcuts";
import { startGamepad } from "../lib/gamepad";
import { toggleLiked } from "../stores/library";
import { interpolatedPosition, player, playerActions } from "../stores/player";
import { settings } from "../stores/settings";
import { togglePalette, togglePanel } from "../stores/ui";

const SEEK_MS = 5_000;
const VOLUME_STEP = 0.05;

/** Asks the search box to take focus (it may already be mounted). */
export const FOCUS_SEARCH_EVENT = "sonora:focus-search";

export default function Shortcuts() {
  const navigate = useNavigate();
  const location = useLocation();
  const table = createMemo(() => resolveShortcuts(settings.value?.shortcuts.overrides));

  const run = (action: ShortcutAction) => {
    const state = player.value;
    switch (action) {
      case "toggle":
        return void playerActions.toggle();
      case "next":
        return void playerActions.next();
      case "previous":
        return void playerActions.previous();
      case "seekForward":
      case "seekBackward": {
        const delta = action === "seekForward" ? SEEK_MS : -SEEK_MS;
        const max = state?.duration_ms || Number.MAX_SAFE_INTEGER;
        return void playerActions.seek(Math.min(max, Math.max(0, interpolatedPosition() + delta)));
      }
      case "volumeUp":
      case "volumeDown": {
        const v = (state?.volume ?? 0.8) + (action === "volumeUp" ? VOLUME_STEP : -VOLUME_STEP);
        return void playerActions.setVolume(Math.min(1, Math.max(0, v)));
      }
      case "mute":
        return void playerActions.toggleMute();
      case "like": {
        const track = state?.current?.track;
        return track ? void toggleLiked(track) : undefined;
      }
      case "shuffle":
        return void playerActions.toggleShuffle();
      case "repeat":
        return void playerActions.cycleRepeat();
      case "search":
      case "searchSlash":
        if (!location.pathname.startsWith("/search")) navigate("/search");
        // Mounted boxes focus themselves; a new one autofocuses.
        return void queueMicrotask(() => window.dispatchEvent(new Event(FOCUS_SEARCH_EVENT)));
      case "queue":
        return togglePanel("queue");
      case "lyrics":
        return togglePanel("lyrics");
      case "palette":
        return togglePalette();
      case "nowPlaying":
        return navigate("/now-playing");
      case "back":
        return history.back();
      case "forward":
        return history.forward();
      case "settings":
        return navigate("/settings");
    }
  };

  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || (e.repeat && e.key === " ")) return;
      const action = actionFor(table(), e);
      if (!action) return;
      e.preventDefault();
      run(action);
    };
    window.addEventListener("keydown", onKey);
    onCleanup(() => window.removeEventListener("keydown", onKey));
    // Gamepad: the same actions, plus moving focus with the D-pad (lib/gamepad.ts).
    onCleanup(startGamepad({ action: run, back: () => history.back() }));
  });

  return null;
}
