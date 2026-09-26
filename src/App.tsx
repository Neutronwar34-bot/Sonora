import { Router, type RouteSectionProps } from "@solidjs/router";
import { type Component, createEffect, lazy, on, onMount } from "solid-js";
import { Dynamic } from "solid-js/web";
import LegalNotice from "./components/LegalNotice";
import MainNav from "./components/MainNav";
import { ContextMenuHost, Toasts } from "./components/Overlays";
import PlayerBar from "./components/PlayerBar";
import QueuePanel from "./components/QueuePanel";
import Shortcuts from "./components/Shortcuts";
import { useDynamicAccent } from "./hooks/dynamicAccent";
import { type LanguagePref, setLanguage, storeLanguagePref } from "./i18n";
import { ipc } from "./ipc";
import { routes } from "./routes";
import type { ShellProps } from "./shells/classic/ClassicShell";
import { loadDownloads } from "./stores/downloads";
import { loadLibrary } from "./stores/library";
import { loadPlayer } from "./stores/player";
import { loadSettings, settings } from "./stores/settings";
import { rightPanel } from "./stores/ui";
import { activeTheme, applyTheme } from "./themes/registry";
import type { ShellId } from "./themes/types";

const SHELLS: Partial<Record<ShellId, Component<ShellProps>>> = {
  classic: lazy(() => import("./shells/classic/ClassicShell")),
};

function Layout(props: RouteSectionProps) {
  const shell = () => SHELLS[activeTheme()?.manifest.shell ?? "classic"] ?? SHELLS.classic;
  return (
    <>
      <Dynamic
        component={shell()}
        nav={<MainNav />}
        player={<PlayerBar />}
        panel={rightPanel() === "queue" ? <QueuePanel /> : undefined}
        toasts={<Toasts />}
      >
        {props.children}
      </Dynamic>
      <ContextMenuHost />
      <Shortcuts />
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
        void loadSettings();
        void loadPlayer();
        void loadLibrary();
        void loadDownloads();
      }),
    );
  });

  // Settings are the source of truth; localStorage only speeds up the next start.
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
        if (!language) return;
        storeLanguagePref(language);
        void setLanguage(language);
      },
    ),
  );

  return <Router root={Layout}>{routes}</Router>;
}

export default App;
