// "You have repeated playlists": crossed syncs made several copies of many
// playlists. The listener reviews the groups (the one kept, its copies) and
// joins them: the copies' songs go to the kept one and the copies leave
// Sonora. Spotify and YouTube Music are never touched.
import { createResource, createSignal, For, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { ipc } from "../ipc";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";

export default function DuplicatePlaylists() {
  const [groups, { refetch }] = createResource(() => ipc.libDuplicatePlaylists().catch(() => []));
  const [open, setOpen] = createSignal(false);
  const [skipped, setSkipped] = createSignal<Set<string>>(new Set());
  const [busy, setBusy] = createSignal(false);
  const copies = () => (groups() ?? []).reduce((n, g) => n + g.copies.length, 0);
  const chosen = () => (groups() ?? []).filter((g) => !skipped().has(g.keep_id));
  const toggle = (id: string) =>
    setSkipped((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  const merge = async () => {
    setBusy(true);
    try {
      const removed = await ipc.libMergeDuplicates(
        chosen().map((g) => ({ keep_id: g.keep_id, copy_ids: g.copies.map(([id]) => id) })),
      );
      showToast(t("plDupes.done", { n: removed }), "success");
      setOpen(false);
      setSkipped(new Set<string>());
      void refetch();
    } catch {
      showToast(t("errors.saveFailed"), "error");
    } finally {
      setBusy(false);
    }
  };
  return (
    <Show when={(groups()?.length ?? 0) > 0}>
      <div data-ui="dupes-banner" role="status">
        <span>{t("plDupes.found", { groups: groups()?.length ?? 0, copies: copies() })}</span>
        <Dynamic component={slot("Button")} onClick={() => setOpen(true)}>
          {t("plDupes.review")}
        </Dynamic>
      </div>
      <Dynamic
        component={slot("Dialog")}
        title={t("plDupes.title")}
        open={open()}
        onClose={() => setOpen(false)}
      >
        <p data-ui="setting-hint">{t("plDupes.hint")}</p>
        <ul data-ui="dupes-list">
          <For each={groups()}>
            {(g) => (
              <li>
                <label data-ui="check">
                  <input
                    type="checkbox"
                    checked={!skipped().has(g.keep_id)}
                    onChange={() => toggle(g.keep_id)}
                  />
                  <span>
                    <strong>{g.name}</strong>
                    <small>
                      {t("plDupes.group", {
                        songs: g.keep_count,
                        copies: g.copies.length,
                        sizes: g.copies.map(([, n]) => n).join(", "),
                      })}
                    </small>
                  </span>
                </label>
              </li>
            )}
          </For>
        </ul>
        <div data-ui="toolbar">
          <Dynamic component={slot("Button")} variant="ghost" onClick={() => setOpen(false)}>
            {t("common.cancel")}
          </Dynamic>
          <Dynamic
            component={slot("Button")}
            variant="primary"
            disabled={busy() || chosen().length === 0}
            onClick={() => void merge()}
          >
            {busy() ? t("plDupes.working") : t("plDupes.merge", { n: chosen().length })}
          </Dynamic>
        </div>
      </Dynamic>
    </Show>
  );
}
