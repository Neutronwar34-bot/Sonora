// Manual review of liked Spotify songs with no equivalent found (T5.20):
// like the review of a sync job, the user searches and picks the right
// song (liked at once and remembered) or skips it.
import { createResource, createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { t } from "../i18n";
import { type Candidate, ipc, type UnmatchedLike } from "../ipc";
import { formatDuration } from "../lib/format";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";
import { CandidateButton } from "../views/Sync";

function Row(p: { like: UnmatchedLike; onDone: () => void }) {
  const [query, setQuery] = createSignal(`${p.like.artists[0] ?? ""} ${p.like.title}`.trim());
  const [results, setResults] = createSignal<Candidate[] | null>(null);
  const [busy, setBusy] = createSignal(false);
  const search = async () => {
    setBusy(true);
    try {
      setResults(await ipc.mirrorSearchLike(p.like.id, query()));
    } catch {
      showToast(t("errors.searchTitle"), "error");
    } finally {
      setBusy(false);
    }
  };
  const pick = async (c: Candidate | null) => {
    try {
      await ipc.mirrorChooseLike(p.like.id, c?.track ?? null);
      if (c) showToast(t("likes.reviewLiked", { title: c.title }), "success");
      p.onDone();
    } catch {
      showToast(t("errors.saveFailed"), "error");
    }
  };
  // Candidates show up by themselves when the row comes into view (no
  // "Search" click per song); the field still allows another search.
  let row: HTMLLIElement | undefined;
  onMount(() => {
    if (!row || typeof IntersectionObserver === "undefined") return;
    const seen = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) {
        seen.disconnect();
        if (results() === null && !busy()) void search();
      }
    });
    seen.observe(row);
    onCleanup(() => seen.disconnect());
  });
  return (
    <li data-ui="sync-review-item" ref={row}>
      <p data-ui="sync-source">
        <span data-ui="track-title">{p.like.title}</span>
        <span data-ui="track-artists">
          {p.like.artists.join(", ")}
          {p.like.duration_ms ? ` · ${formatDuration(p.like.duration_ms)}` : ""}
        </span>
      </p>
      <Show when={results()}>
        {(list) => (
          <div data-ui="sync-candidates">
            <For each={list()} fallback={<p data-ui="setting-hint">{t("sync.noCandidates")}</p>}>
              {(c) => <CandidateButton c={c} chosen={false} onPick={() => void pick(c)} />}
            </For>
          </div>
        )}
      </Show>
      <form
        data-ui="toolbar"
        onSubmit={(e) => {
          e.preventDefault();
          void search();
        }}
      >
        <input
          data-ui="input"
          type="search"
          aria-label={t("sync.searchManually")}
          value={query()}
          onInput={(e) => setQuery(e.currentTarget.value)}
        />
        <Dynamic
          component={slot("Button")}
          disabled={busy() || !query().trim()}
          onClick={() => void search()}
        >
          {t("sync.search")}
        </Dynamic>
        <Dynamic component={slot("Button")} variant="ghost" onClick={() => void pick(null)}>
          {t("sync.skip")}
        </Dynamic>
      </form>
    </li>
  );
}

/** "N liked songs without a match: review" and the list itself. */
export default function UnmatchedLikes(p: { startOpen?: boolean }) {
  const [open, setOpen] = createSignal(!!p.startOpen);
  const [list, { refetch }] = createResource(() =>
    ipc.mirrorUnmatchedLikes().catch(() => [] as UnmatchedLike[]),
  );
  return (
    <Show when={(list()?.length ?? 0) > 0}>
      <section data-ui="unmatched-likes">
        <p data-ui="setting-hint">{t("likes.unmatched", { n: list()?.length ?? 0 })}</p>
        <Dynamic component={slot("Button")} onClick={() => setOpen((o) => !o)}>
          {open() ? t("likes.reviewHide") : t("likes.review")}
        </Dynamic>
        <Show when={open()}>
          <ul data-ui="sync-review-list">
            <For each={(list() ?? []).slice(0, 100)}>
              {(like) => <Row like={like} onDone={() => void refetch()} />}
            </For>
          </ul>
        </Show>
      </section>
    </Show>
  );
}
