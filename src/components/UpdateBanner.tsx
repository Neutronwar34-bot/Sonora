// "There's a new Sonora": checks the GitHub releases a little after start
// and every few hours; one tap downloads and installs it (PC: restarts into
// it; phone: Android's installer opens and only asks for permission).
import { createSignal, onCleanup, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { ipc, type UpdateInfo } from "../ipc";
import { isAndroid } from "../lib/platform";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";

const FIRST_CHECK_MS = 20_000;
const EVERY_MS = 6 * 3600_000;
/** The version the listener said "later" to (asked again for the next one). */
const LATER_KEY = "sonora.update.later";

async function address(): Promise<string> {
  try {
    return (await ipc.appFlagGet("update_url"))?.trim() ?? "";
  } catch {
    return "";
  }
}

export default function UpdateBanner() {
  const [found, setFound] = createSignal<UpdateInfo | null>(null);
  const [busy, setBusy] = createSignal(false);

  const check = async () => {
    try {
      const info = await ipc.updateCheck(await address());
      let later: string | null = null;
      try {
        later = localStorage.getItem(LATER_KEY);
      } catch {
        // No storage: always offered.
      }
      if (info && info.version !== later) setFound(info);
    } catch {
      // Offline or no release yet: nothing to say.
    }
  };

  onMount(() => {
    const first = setTimeout(() => void check(), FIRST_CHECK_MS);
    const every = setInterval(() => void check(), EVERY_MS);
    onCleanup(() => {
      clearTimeout(first);
      clearInterval(every);
    });
  });

  const later = () => {
    const v = found()?.version;
    try {
      if (v) localStorage.setItem(LATER_KEY, v);
    } catch {
      // The banner comes back next start.
    }
    setFound(null);
  };

  const install = async () => {
    setBusy(true);
    showToast(t("update.downloading"), "info");
    try {
      const done = await ipc.updateInstall(await address());
      if (isAndroid) {
        showToast(done ? t("update.androidInstaller") : t("update.androidPermission"), "info");
      }
    } catch (e) {
      const detail = (e as { message?: string })?.message;
      showToast(detail ? `${t("update.failed")} (${detail})` : t("update.failed"), "error");
    } finally {
      setBusy(false);
    }
  };

  return (
    <Show when={found()}>
      {(f) => (
        <div data-ui="update-banner" role="status">
          <span>{t("update.ready", { version: f().version })}</span>
          <Dynamic
            component={slot("Button")}
            variant="primary"
            disabled={busy()}
            onClick={() => void install()}
          >
            {busy() ? t("update.downloadingShort") : t("update.install")}
          </Dynamic>
          <Dynamic component={slot("Button")} variant="ghost" disabled={busy()} onClick={later}>
            {t("update.later")}
          </Dynamic>
        </div>
      )}
    </Show>
  );
}
