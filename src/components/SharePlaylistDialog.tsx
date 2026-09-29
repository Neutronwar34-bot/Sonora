// Share a playlist with friends through the Sonora cloud: visible to all of
// them, and optionally editable by one.
import { createResource, createSignal, For, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { ipc } from "../ipc";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";

export default function SharePlaylistDialog(p: {
  playlistId: string;
  open: boolean;
  onClose: () => void;
}) {
  const [friends] = createResource(
    () => p.open,
    (open) => (open ? ipc.friendsList().then((l) => l.filter((f) => f.status === "accepted")) : []),
  );
  const [visible, setVisible] = createSignal(true);
  const [editor, setEditor] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const save = async () => {
    setBusy(true);
    try {
      await ipc.playlistShare(p.playlistId, visible(), editor() || null);
      showToast(t(visible() ? "sharePl.shared" : "sharePl.private"), "success");
      p.onClose();
    } catch (e) {
      const detail = (e as { message?: string })?.message;
      showToast(detail ? `${t("sharePl.failed")} (${detail})` : t("sharePl.failed"), "error");
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dynamic
      component={slot("Dialog")}
      open={p.open}
      title={t("sharePl.title")}
      onClose={p.onClose}
    >
      <Show
        when={!friends.error}
        fallback={<p data-ui="setting-hint">{t("sharePl.needAccount")}</p>}
      >
        <label data-ui="check">
          <input
            type="checkbox"
            checked={visible()}
            onChange={(e) => setVisible(e.currentTarget.checked)}
          />
          {t("sharePl.visible")}
        </label>
        <label data-ui="field">
          <span>{t("sharePl.editor")}</span>
          <select
            data-ui="select"
            value={editor()}
            onChange={(e) => setEditor(e.currentTarget.value)}
          >
            <option value="">{t("sharePl.nobody")}</option>
            <For each={friends() ?? []}>{(f) => <option value={f.id}>{f.name}</option>}</For>
          </select>
        </label>
        <div data-ui="dialog-actions">
          <Dynamic component={slot("Button")} variant="ghost" onClick={p.onClose}>
            {t("common.cancel")}
          </Dynamic>
          <Dynamic
            component={slot("Button")}
            variant="primary"
            disabled={busy()}
            onClick={() => void save()}
          >
            {t("common.save")}
          </Dynamic>
        </div>
      </Show>
    </Dynamic>
  );
}
