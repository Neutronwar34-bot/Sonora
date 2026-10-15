// Likes import window (T5.40): every liked Spotify song goes by as it is
// searched, those without an equivalent pile up in a list, and the loop
// runs until none is left. Closing the window lets it continue behind.
// In "restore" mode it gives back to Spotify the likes a sync bug removed
// there; it waits for the user to start it.
import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { events, ipc, type LikesImportProgress } from "../ipc";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";
import UnmatchedLikes from "./UnmatchedLikes";

export default function LikesImportDialog(p: { mode?: "import" | "restore"; onClose: () => void }) {
  let ref: HTMLDialogElement | undefined;
  const restore = () => p.mode === "restore";
  const [started, setStarted] = createSignal(!restore());
  const [probable, setProbable] = createSignal(true);
  const [progress, setProgress] = createSignal<LikesImportProgress | null>(null);
  const [failed, setFailed] = createSignal<string[]>([]);
  const [reviewing, setReviewing] = createSignal(false);
  onMount(() => {
    ref?.showModal();
    let unlisten: (() => void) | undefined;
    void events.likesImportProgress
      .listen((e) => {
        setProgress(e.payload);
        if (e.payload.failed.length > 0)
          setFailed((f) => [...e.payload.failed, ...f].slice(0, 500));
      })
      .then((u) => {
        unlisten = u;
      })
      .catch(() => undefined);
    onCleanup(() => unlisten?.());
  });
  const start = async () => {
    setStarted(true);
    try {
      await ipc.mirrorRestoreLikes(probable());
    } catch (e) {
      showToast(t("likes.syncFailed", { error: String(e) }), "error");
    }
  };
  const pct = () => {
    const s = progress();
    return s && s.total > 0 ? Math.round((s.done / s.total) * 100) : 0;
  };
  const phase = () => progress()?.phase ?? "reading";
  const title = () => (restore() ? t("likesRestore.title") : t("likesImport.title"));
  const status = () => {
    const s = progress();
    if (phase() === "reading")
      return restore() ? t("likesRestore.reading") : t("likesImport.reading");
    if (phase() === "done") {
      return restore()
        ? t("likesRestore.done", {
            restored: s?.restored ?? 0,
            found: s?.found ?? 0,
            missing: s?.missing ?? 0,
          })
        : t("likesImport.done", { found: s?.found ?? 0, missing: s?.missing ?? 0 });
    }
    if (phase() === "error") return t("likesImport.error", { error: s?.error ?? "" });
    return t("likesImport.progress", { done: s?.done ?? 0, total: s?.total ?? 0 });
  };
  return (
    <dialog
      ref={ref}
      data-ui="likes-import"
      aria-label={title()}
      onCancel={(e) => {
        e.preventDefault();
        p.onClose();
      }}
    >
      <h2 data-ui="shelf-title">{title()}</h2>
      <Show
        when={started()}
        fallback={
          <>
            <p data-ui="setting-hint">{t("likesRestore.intro")}</p>
            <label data-ui="likes-restore-probable">
              <input
                type="checkbox"
                checked={probable()}
                onChange={(e) => setProbable(e.currentTarget.checked)}
              />
              {t("likesRestore.probable")}
            </label>
            <Dynamic component={slot("Button")} onClick={() => void start()}>
              {t("likesRestore.start")}
            </Dynamic>
            <Dynamic component={slot("Button")} onClick={() => p.onClose()}>
              {t("common.cancel")}
            </Dynamic>
          </>
        }
      >
        <p data-ui="setting-hint" role="status">
          {status()}
        </p>
        <div data-ui="likes-import-bar" aria-hidden="true">
          <span style={{ width: `${pct()}%` }} />
        </div>
        <div data-ui="likes-import-stats">
          <span data-ui="likes-import-found">✓ {progress()?.found ?? 0}</span>
          <Show when={restore()}>
            <span data-ui="likes-import-found">↺ {progress()?.restored ?? 0}</span>
          </Show>
          <span data-ui="likes-import-missing">✕ {progress()?.missing ?? 0}</span>
          <span>{pct()} %</span>
        </div>
        <Show when={progress()?.current}>
          {(c) => (
            <p data-ui="likes-import-current">
              <span data-ui="eyebrow">{t("likesImport.current")}</span>
              {c()}
            </p>
          )}
        </Show>
        <Show when={failed().length > 0}>
          <h3 data-ui="np-card-title">
            {restore() ? t("likesRestore.failed") : t("likesImport.failed")}
          </h3>
          <ul data-ui="likes-import-failed">
            <For each={failed()}>{(f) => <li>{f}</li>}</For>
          </ul>
          <Show when={!restore()}>
            <Show
              when={phase() === "done" && (progress()?.missing ?? 0) > 0}
              fallback={<p data-ui="setting-hint">{t("likesImport.reviewHint")}</p>}
            >
              <Show
                when={reviewing()}
                fallback={
                  <Dynamic
                    component={slot("Button")}
                    variant="primary"
                    onClick={() => setReviewing(true)}
                  >
                    {t("likesImport.reviewNow")}
                  </Dynamic>
                }
              >
                <UnmatchedLikes startOpen />
              </Show>
            </Show>
          </Show>
        </Show>
        <Dynamic component={slot("Button")} onClick={() => p.onClose()}>
          {phase() === "done" || phase() === "error"
            ? t("common.close")
            : t("likesImport.background")}
        </Dynamic>
      </Show>
    </dialog>
  );
}
