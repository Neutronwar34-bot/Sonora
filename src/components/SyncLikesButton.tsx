// "Sincronizar me gusta" (T5.1): brings the base platform's likes now, with
// the matching progress live. On the phone the likes come through the
// Sonora account, so the button syncs with the cloud instead.
import { createSignal, onCleanup, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { events, ipc, type MirrorChanged } from "../ipc";
import { isAndroid } from "../lib/platform";
import { settings } from "../stores/settings";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";
import LikesImportDialog from "./LikesImportDialog";

export default function SyncLikesButton(p: { showStatus?: boolean }) {
  const [status, setStatus] = createSignal<MirrorChanged | null>(null);
  const [busy, setBusy] = createSignal(false);
  onMount(() => {
    if (isAndroid) return;
    void ipc
      .mirrorStatus()
      .then(setStatus)
      .catch(() => undefined);
    let unlisten: (() => void) | undefined;
    void events.mirrorChanged
      .listen((e) => setStatus(e.payload))
      .then((u) => {
        unlisten = u;
      })
      .catch(() => undefined);
    onCleanup(() => unlisten?.());
  });
  const connected = () => {
    const a = settings.value?.accounts;
    return isAndroid || !!a?.spotify_user || !!a?.ytm_user;
  };
  const progress = () => {
    const s = status();
    if (!s?.running || !s.match_total) return null;
    return t("likes.syncProgress", { done: s.match_done, total: s.match_total });
  };
  const [importing, setImporting] = createSignal(false);
  const sync = async () => {
    // On the PC: the import window, song by song, until none is left (T5.40).
    if (!isAndroid && settings.value?.accounts.spotify_user) {
      setImporting(true);
      try {
        await ipc.mirrorImportLikes();
      } catch (e) {
        showToast(t("likes.syncFailed", { error: String(e) }), "error");
      }
      return;
    }
    setBusy(true);
    showToast(t("likes.syncStarted"));
    try {
      if (isAndroid) await ipc.cloudSyncNow();
      else await ipc.mirrorSyncLikes();
      showToast(t("likes.synced"), "success");
    } catch (e) {
      showToast(t("likes.syncFailed", { error: String(e) }), "error");
    } finally {
      setBusy(false);
    }
  };
  return (
    <Show when={connected()}>
      <Dynamic component={slot("Button")} disabled={busy()} onClick={() => void sync()}>
        {busy() ? t("likes.syncing") : t("likes.sync")}
      </Dynamic>
      <Show when={importing()}>
        <LikesImportDialog onClose={() => setImporting(false)} />
      </Show>
      <Show when={p.showStatus !== false && progress()}>
        {(text) => (
          <span data-ui="setting-hint" role="status">
            {text()}
          </span>
        )}
      </Show>
    </Show>
  );
}
