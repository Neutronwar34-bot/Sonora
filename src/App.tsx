import { Router, type RouteSectionProps } from "@solidjs/router";
import { type Component, createEffect, createSignal, lazy, on, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import CommandPalette from "./components/CommandPalette";
import CreditsDialogHost from "./components/CreditsDialog";
import EqualizerPanel from "./components/EqualizerPanel";
import IntroVideo from "./components/IntroVideo";
import LegalNotice from "./components/LegalNotice";
import LyricsPanel from "./components/LyricsPanel";
import MainNav from "./components/MainNav";
import { ContextMenuHost, Toasts } from "./components/Overlays";
import PlayerBar from "./components/PlayerBar";
import PlaylistPickerHost from "./components/PlaylistPicker";
import PlaylistTools from "./components/PlaylistTools";
import QueuePanel from "./components/QueuePanel";
import ReleaseLink from "./components/ReleaseLink";
import { ShareDialogHost } from "./components/ShareDialog";
import Shortcuts from "./components/Shortcuts";
import SmartPlaylistEditor from "./components/SmartPlaylistEditor";
import Splash from "./components/Splash";
import { useDynamicAccent } from "./hooks/dynamicAccent";
import { type LanguagePref, locale, setLanguage, setVoice, storeLanguagePref, t } from "./i18n";
import { ipc } from "./ipc";
import { isAndroid } from "./lib/platform";
import { routes } from "./routes";
import type { ShellProps } from "./shells/classic/ClassicShell";
import { loadConnect } from "./stores/connect";
import { loadDownloads } from "./stores/downloads";
import { loadEnrich } from "./stores/enrich";
import { loadHidden } from "./stores/hidden";
import { loadLibrary } from "./stores/library";
import { loadPlayer } from "./stores/player";
import { loadSettings, settings } from "./stores/settings";
import { closeSmartEditor, rightPanel, showToast, smartEditor } from "./stores/ui";
import { activeTheme, applyTheme } from "./themes/registry";
import type { ShellId } from "./themes/types";

const MobileShell = lazy(() => import("./shells/mobile/MobileShell"));

/** Phones (Android) and narrow windows use the touch layout. */
const MOBILE_QUERY = "(max-width: 600px)";
const [narrow, setNarrow] = createSignal(
  typeof matchMedia === "function" ? matchMedia(MOBILE_QUERY).matches : false,
);
if (typeof matchMedia === "function") {
  matchMedia(MOBILE_QUERY).addEventListener("change", (e) => setNarrow(e.matches));
}

const SHELLS: Partial<Record<ShellId, Component<ShellProps>>> = {
  classic: lazy(() => import("./shells/classic/ClassicShell")),
  editorial: lazy(() => import("./shells/editorial/EditorialShell")),
  console: lazy(() => import("./shells/console/ConsoleShell")),
  windows: lazy(() => import("./shells/windows/WindowsShell")),
};

function Layout(props: RouteSectionProps) {
  const shell = () =>
    isAndroid || narrow()
      ? MobileShell
      : (SHELLS[activeTheme()?.manifest.shell ?? "classic"] ?? SHELLS.classic);
  return (
    <>
      <Dynamic
        component={shell()}
        nav={<MainNav />}
        player={<PlayerBar />}
        panel={
          rightPanel() === "queue" ? (
            <QueuePanel />
          ) : rightPanel() === "lyrics" ? (
            <LyricsPanel />
          ) : rightPanel() === "equalizer" ? (
            <EqualizerPanel />
          ) : undefined
        }
        toasts={<Toasts />}
      >
        {props.children}
      </Dynamic>
      <ContextMenuHost />
      <ReleaseLink />
      <CreditsDialogHost />
      <PlaylistPickerHost />
      <ShareDialogHost />
      <Shortcuts />
      <CommandPalette />
      <PlaylistTools />
      <Show when={smartEditor()} keyed>
        {(ed) => (
          <SmartPlaylistEditor
            open
            playlistId={ed.playlistId}
            initial={ed.initial}
            onClose={closeSmartEditor}
          />
        )}
      </Show>
      <LegalNotice />
    </>
  );
}

function App() {
  useDynamicAccent();
  onMount(() => {
    // Two frames: the first schedules paint, the second runs after it.
    requestAnimationFrame(() =>
      requestAnimationFrame(() => {
        void ipc.appReady();
        // A crash note from the last run (phones have no console to read it).
        void ipc
          .lastCrash()
          .then((note) => {
            if (note) showToast(t("errors.lastCrash", { note }), "error");
          })
          .catch(() => undefined);
        void loadSettings();
        void loadPlayer();
        void loadLibrary();
        void loadDownloads();
        void loadEnrich();
        void loadHidden();
        void loadConnect();
      }),
    );
  });

  // Settings are the source of truth; localStorage only speeds up the next start.
  createEffect(
    on(
      () => settings.value?.appearance.theme,
      (theme) => {
        if (theme && theme !== activeTheme()?.manifest.id) {
          const first = !activeTheme();
          void applyTheme(theme).then((ms) => {
            // Budget: 250 ms (docs/03-rendimiento.md). Shown in development only.
            if (import.meta.env.DEV && !first) {
              showToast(t("settings.themeApplied", { ms: Math.round(ms) }), "info");
            }
          });
        }
      },
    ),
  );
  // Color variant (e.g. Ma's "Yoru"): only when the active theme offers it.
  createEffect(() => {
    const variant = settings.value?.appearance.theme_variant;
    const offered = activeTheme()?.manifest.variants?.some((v) => v.id === variant);
    if (variant && offered) document.documentElement.dataset.scheme = variant;
    else delete document.documentElement.dataset.scheme;
  });
  // Reduced effects (setting, or automatic on low battery): themes drop blur and motion.
  const [lowBattery, setLowBattery] = createSignal(false);
  onMount(() => {
    const nav = navigator as Navigator & {
      getBattery?: () => Promise<{
        level: number;
        charging: boolean;
        addEventListener: (type: string, f: () => void) => void;
      }>;
    };
    void nav.getBattery?.().then((b) => {
      const update = () => setLowBattery(!b.charging && b.level < 0.2);
      update();
      b.addEventListener("levelchange", update);
      b.addEventListener("chargingchange", update);
    });
  });
  createEffect(() => {
    const reduced = (settings.value?.appearance.reduced_effects ?? false) || lowBattery();
    if (reduced) document.documentElement.dataset.effects = "reduced";
    else delete document.documentElement.dataset.effects;
  });
  // Theme voice: its phrasing overrides, for the current language.
  createEffect(() => setVoice(activeTheme()?.manifest.voice?.[locale()] ?? null));
  createEffect(
    on(
      () => settings.value?.appearance.language,
      (language?: LanguagePref) => {
        if (!language) return;
        storeLanguagePref(language);
        void setLanguage(language);
      },
    ),
  );

  const [introDone, setIntroDone] = createSignal(false);
  return (
    <>
      <Router root={Layout}>{routes}</Router>
      {/* Mamut's intro on top, Sonora's loading screen right under it from the
          start (the app loads behind both): when the intro fades out the
          loading screen is already there, and it stays until all is loaded. */}
      <Splash hold={!introDone()} />
      <Show when={!introDone()}>
        <IntroVideo onDone={() => setIntroDone(true)} />
      </Show>
    </>
  );
}

export default App;
