// Sync (docs/specs/sync.md, "Interfaz"): start an import or an export, follow
// the jobs live, review doubtful matches (three best candidates, manual
// search, skip) and keep a CSV report. Spotify without the Web API: public
// links in, playlist files out.
import { A } from "@solidjs/router";
import { createMemo, createResource, createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import { Dynamic } from "solid-js/web";
import { Icon } from "../components/Icon";
import RestoreLikesButton from "../components/RestoreLikesButton";
import SyncLikesButton from "../components/SyncLikesButton";
import UnmatchedLikes from "../components/UnmatchedLikes";
import { candidateTrack, previewTrack } from "../hooks/trackActions";
import { type MessageKey, t } from "../i18n";
import { type Candidate, events, type ItemView, ipc, type JobView } from "../ipc";
import { formatDuration } from "../lib/format";
import { playlistTitle } from "../lib/playlistName";
import { library } from "../stores/library";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";

type Direction = "import" | "export";

const PROVIDER_NAME: Record<string, MessageKey> = {
  ytm: "sync.provider.ytm",
  spotify: "sync.provider.spotify",
  spotify_public: "sync.provider.spotifyPublic",
  youtube: "sync.provider.youtube",
};

const STATE_NAME: Record<string, MessageKey> = {
  reading: "sync.state.reading",
  matching: "sync.state.matching",
  review: "sync.state.review",
  writing: "sync.state.writing",
  done: "sync.state.done",
  failed: "sync.state.failed",
  cancelled: "sync.state.cancelled",
};

const ACTIVE = new Set(["reading", "matching", "writing"]);

function providerName(key: string): string {
  const k = PROVIDER_NAME[key];
  return k ? t(k) : key;
}

/** Why a job waits, in words. */
function waitReason(job: JobView): string | null {
  const e = job.error;
  if (!e) return null;
  if (e === "quota") return t("sync.wait.quota");
  if (e.startsWith("rate_limited")) return t("sync.wait.rate");
  if (e.toLowerCase().includes("premium")) return t("sync.wait.premium");
  return e;
}

function failMessage(e: unknown): string {
  const detail = (e as { message?: string })?.message;
  return detail ? `${t("sync.failed")} (${detail})` : t("sync.failed");
}

function NewSync(p: { onStarted: (id: number) => void }) {
  const [providers] = createResource(() => ipc.syncProviders().catch(() => []));
  const [direction, setDirection] = createSignal<Direction>("import");
  const [provider, setProvider] = createSignal("spotify_public");
  const [source, setSource] = createSignal("");
  const [onlyAuto, setOnlyAuto] = createSignal(false);
  const [busy, setBusy] = createSignal(false);

  const usable = createMemo(() =>
    (providers() ?? []).filter((x) => (direction() === "export" ? x.can_write : true)),
  );
  const current = () => (providers() ?? []).find((x) => x.key === provider());
  const [remote] = createResource(
    () =>
      direction() === "import" && current()?.connected && current()?.can_list ? provider() : null,
    (key) => ipc.syncRemotePlaylists(key).catch(() => []),
  );
  const localLists = () => library.playlists.filter((l) => !l.smart);

  const sourceName = () => {
    if (direction() === "export") {
      const l = localLists().find((x) => x.id === source());
      return l ? playlistTitle(l) : "";
    }
    const r = (remote() ?? []).find((x) => x.id === source());
    return r?.title ?? t("sync.importedName");
  };

  const start = async () => {
    setBusy(true);
    try {
      const id = await ipc.syncStart(direction(), provider(), source(), sourceName(), onlyAuto());
      showToast(t("sync.started"), "success");
      setSource("");
      p.onStarted(id);
    } catch (e) {
      showToast(failMessage(e), "error");
    } finally {
      setBusy(false);
    }
  };

  return (
    <section data-ui="sync-new" aria-labelledby="sync-new-title">
      <h2 id="sync-new-title" data-ui="shelf-title">
        {t("sync.new")}
      </h2>
      <div data-ui="toolbar">
        <select
          data-ui="select"
          aria-label={t("sync.direction")}
          value={direction()}
          onChange={(e) => {
            const d = e.currentTarget.value as Direction;
            setDirection(d);
            setSource("");
            if (d === "export" && provider() === "spotify_public") setProvider("ytm");
          }}
        >
          <option value="import">{t("sync.direction.import")}</option>
          <option value="export">{t("sync.direction.export")}</option>
        </select>
        <select
          data-ui="select"
          aria-label={t("sync.provider")}
          value={provider()}
          onChange={(e) => {
            setProvider(e.currentTarget.value);
            setSource("");
          }}
        >
          <For each={usable()}>
            {(x) => (
              <option value={x.key} selected={x.key === provider()}>
                {providerName(x.key)}
                {x.connected ? "" : ` (${t("sync.notConnected")})`}
              </option>
            )}
          </For>
        </select>
      </div>

      <Show
        when={current()?.connected}
        fallback={
          <p data-ui="setting-hint">
            {t("sync.connectFirst")} <A href="/settings/accounts">{t("sync.openSettings")}</A>
          </p>
        }
      >
        <Show
          when={direction() === "export"}
          fallback={
            <Show
              when={current()?.can_list}
              fallback={
                <input
                  data-ui="input"
                  type="url"
                  aria-label={t("sync.link")}
                  placeholder={t("sync.linkPlaceholder")}
                  value={source()}
                  onInput={(e) => setSource(e.currentTarget.value)}
                />
              }
            >
              <select
                data-ui="select"
                aria-label={t("sync.remotePlaylist")}
                value={source()}
                onChange={(e) => setSource(e.currentTarget.value)}
              >
                <option value="">
                  {remote.loading ? t("common.loading") : t("sync.choosePlaylist")}
                </option>
                <For each={remote() ?? []}>
                  {(r) => (
                    <option value={r.id} selected={r.id === source()}>
                      {r.title}
                      {r.track_count != null ? ` · ${r.track_count}` : ""}
                    </option>
                  )}
                </For>
              </select>
            </Show>
          }
        >
          <select
            data-ui="select"
            aria-label={t("sync.localPlaylist")}
            value={source()}
            onChange={(e) => setSource(e.currentTarget.value)}
          >
            <option value="">{t("sync.choosePlaylist")}</option>
            <For each={localLists()}>
              {(l) => (
                <option value={l.id} selected={l.id === source()}>
                  {playlistTitle(l)} · {l.track_count}
                </option>
              )}
            </For>
          </select>
        </Show>
        <label data-ui="check-row">
          <input
            type="checkbox"
            checked={onlyAuto()}
            onChange={(e) => setOnlyAuto(e.currentTarget.checked)}
          />
          {t("sync.onlyAuto")}
        </label>
        <Dynamic
          component={slot("Button")}
          variant="primary"
          disabled={busy() || !source().trim()}
          onClick={() => void start()}
        >
          {t("sync.start")}
        </Dynamic>
      </Show>

      <Show when={provider().startsWith("spotify")}>
        <p data-ui="setting-hint">
          {direction() === "export" ? t("sync.spotifyFileExport") : t("sync.spotifyPublicHint")}
        </p>
      </Show>
    </section>
  );
}

export function CandidateButton(p: { c: Candidate; chosen: boolean; onPick: () => void }) {
  const playable = () => candidateTrack(p.c);
  return (
    <div data-ui="candidate-row">
      <button
        type="button"
        data-ui="sync-candidate"
        aria-pressed={p.chosen}
        onClick={p.onPick}
        title={p.c.title}
      >
        <Dynamic component={slot("CoverArt")} url={p.c.thumbnail} size={40} alt="" />
        <span data-ui="sync-candidate-text">
          <span data-ui="track-title">{p.c.title}</span>
          <span data-ui="track-artists">
            {p.c.artists.join(", ")}
            {p.c.duration_ms ? ` · ${formatDuration(p.c.duration_ms)}` : ""}
            {p.c.video ? ` · ${t("sync.video")}` : ""}
          </span>
        </span>
        <span data-ui="sync-score">{Math.round((p.c.score ?? 0) * 100)} %</span>
      </button>
      <Show when={playable()}>
        {(tr) => (
          <button
            type="button"
            data-ui="icon-button"
            aria-label={t("sync.preview")}
            title={t("sync.preview")}
            onClick={() => void previewTrack(tr())}
          >
            <Icon name="play" />
          </button>
        )}
      </Show>
    </div>
  );
}

function ReviewItem(p: { job: number; item: ItemView; onChange: () => void }) {
  const [query, setQuery] = createSignal(
    `${p.item.source.artists[0] ?? ""} ${p.item.source.title}`.trim(),
  );
  const [results, setResults] = createSignal<Candidate[] | null>(null);
  const [busy, setBusy] = createSignal(false);
  const candidates = () => results() ?? p.item.candidates;
  const pick = async (id: string | null) => {
    try {
      await ipc.syncChoose(p.job, p.item.position, id);
      p.onChange();
    } catch (e) {
      showToast(failMessage(e), "error");
    }
  };
  const search = async () => {
    setBusy(true);
    try {
      setResults(await ipc.syncSearch(p.job, p.item.position, query()));
    } catch (e) {
      showToast(failMessage(e), "error");
    } finally {
      setBusy(false);
    }
  };
  return (
    <li data-ui="sync-review-item" data-state={p.item.state}>
      <p data-ui="sync-source">
        <span data-ui="track-title">{p.item.source.title}</span>
        <span data-ui="track-artists">
          {p.item.source.artists.join(", ")}
          {p.item.source.duration_ms ? ` · ${formatDuration(p.item.source.duration_ms)}` : ""}
        </span>
      </p>
      <div data-ui="sync-candidates">
        <For each={candidates()} fallback={<p data-ui="setting-hint">{t("sync.noCandidates")}</p>}>
          {(c) => (
            <CandidateButton
              c={c}
              chosen={p.item.chosen_id === c.id}
              onPick={() => void pick(c.id)}
            />
          )}
        </For>
      </div>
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
        <Dynamic
          component={slot("Button")}
          variant="ghost"
          aria-pressed={p.item.state === "skipped"}
          onClick={() => void pick(null)}
        >
          {t("sync.skip")}
        </Dynamic>
      </form>
    </li>
  );
}

function Review(p: { job: JobView; onClose: () => void }) {
  const [filter, setFilter] = createSignal<"review" | "not_found" | "all">("review");
  const [items, { refetch }] = createResource(
    () => p.job.id,
    (id) => ipc.syncJobItems(id).catch(() => [] as ItemView[]),
  );
  const shown = () =>
    (items() ?? []).filter((i) =>
      filter() === "all"
        ? true
        : filter() === "review"
          ? i.state === "review" || (i.state === "chosen" && i.candidates.length > 1)
          : i.state === "not_found" || i.state === "skipped",
    );
  const finish = async () => {
    try {
      await ipc.syncResume(p.job.id);
      p.onClose();
    } catch (e) {
      showToast(failMessage(e), "error");
    }
  };
  return (
    <section data-ui="sync-review" aria-labelledby="sync-review-title">
      <h2 id="sync-review-title" data-ui="shelf-title">
        {t("sync.reviewTitle", { name: p.job.source_name })}
      </h2>
      <Dynamic
        component={slot("Tabs")}
        tabs={[
          { id: "review", label: t("sync.filter.review", { n: p.job.review }) },
          { id: "not_found", label: t("sync.filter.notFound", { n: p.job.not_found }) },
          { id: "all", label: t("sync.filter.all") },
        ]}
        active={filter()}
        onChange={(id: string) => setFilter(id as "review" | "not_found" | "all")}
      />
      <ul data-ui="sync-review-list">
        <For each={shown()} fallback={<p data-ui="setting-hint">{t("sync.nothingToReview")}</p>}>
          {(item) => <ReviewItem job={p.job.id} item={item} onChange={() => void refetch()} />}
        </For>
      </ul>
      <div data-ui="toolbar">
        <Show when={p.job.state === "review"}>
          <Dynamic component={slot("Button")} variant="primary" onClick={() => void finish()}>
            {t("sync.finishReview")}
          </Dynamic>
        </Show>
        <Dynamic component={slot("Button")} variant="ghost" onClick={p.onClose}>
          {t("common.close")}
        </Dynamic>
      </div>
    </section>
  );
}

function JobRow(p: { job: JobView; onReview: () => void }) {
  const j = () => p.job;
  const done = () => j().matched + j().not_found + j().review;
  const pct = () => (j().total ? Math.round((done() / j().total) * 100) : 0);
  const act = async (f: () => Promise<unknown>) => {
    try {
      await f();
    } catch (e) {
      showToast(failMessage(e), "error");
    }
  };
  return (
    <li data-ui="sync-job" data-state={j().state}>
      <div data-ui="sync-job-meta">
        <span data-ui="track-title">
          {j().direction === "import" ? "↓ " : "↑ "}
          {j().source_name}
        </span>
        <span data-ui="track-artists">
          {providerName(j().provider)} · {t(STATE_NAME[j().state] ?? "sync.state.reading")}
          <Show when={j().total > 0}>
            {" · "}
            {t("sync.counts", {
              found: j().matched,
              review: j().review,
              missing: j().not_found,
              total: j().total,
            })}
          </Show>
        </span>
        <Show when={waitReason(j())}>{(w) => <span data-ui="setting-hint">{w()}</span>}</Show>
        <Show when={ACTIVE.has(j().state)}>
          <progress
            data-ui="download-progress"
            max={100}
            value={pct()}
            aria-label={j().source_name}
          />
        </Show>
      </div>
      <div data-ui="sync-job-actions">
        <Show when={j().state === "review" || j().state === "done"}>
          <Dynamic component={slot("Button")} variant="ghost" onClick={p.onReview}>
            {j().state === "review" ? t("sync.review") : t("sync.details")}
          </Dynamic>
        </Show>
        <Show when={j().error && ACTIVE.has(j().state)}>
          <Dynamic
            component={slot("Button")}
            variant="ghost"
            onClick={() => void act(() => ipc.syncResume(j().id))}
          >
            {t("sync.retry")}
          </Dynamic>
        </Show>
        <Show when={j().state === "done"}>
          <Dynamic
            component={slot("Button")}
            variant="ghost"
            onClick={() =>
              void act(async () => {
                const path = await ipc.syncSaveReport(j().id);
                if (path) showToast(t("sync.reportSaved"), "success");
              })
            }
          >
            {t("sync.report")}
          </Dynamic>
        </Show>
        <Show when={ACTIVE.has(j().state) || j().state === "review"}>
          <Dynamic
            component={slot("Button")}
            variant="ghost"
            onClick={() => void act(() => ipc.syncCancel(j().id))}
          >
            {t("common.cancel")}
          </Dynamic>
        </Show>
      </div>
    </li>
  );
}

export default function SyncView() {
  const [jobs, setJobs] = createStore<{ list: JobView[] }>({ list: [] });
  const [reviewing, setReviewing] = createSignal<number | null>(null);
  const load = async () => setJobs("list", reconcile(await ipc.syncJobs().catch(() => [])));
  let unlisten: (() => void) | undefined;
  onMount(() => {
    void load();
    void events.syncJobChanged
      .listen((e) => {
        const job = e.payload.job;
        const i = jobs.list.findIndex((x) => x.id === job.id);
        if (i >= 0) setJobs("list", i, reconcile(job));
        else setJobs("list", (l) => [job, ...l]);
      })
      .then((u) => {
        unlisten = u;
      })
      // Outside Tauri (tests) there is no event bus.
      .catch(() => undefined);
  });
  onCleanup(() => unlisten?.());
  const reviewJob = () => jobs.list.find((j) => j.id === reviewing());

  return (
    <section data-ui="view" data-view="sync">
      <Dynamic component={slot("PageTitle")} text={t("nav.sync")} />
      <Show
        when={reviewJob()}
        fallback={
          <>
            <section data-ui="sync-likes" aria-labelledby="sync-likes-title">
              <h2 id="sync-likes-title" data-ui="shelf-title">
                {t("likes.title")}
              </h2>
              <p data-ui="setting-hint">{t("likes.hint")}</p>
              <SyncLikesButton />
              <RestoreLikesButton />
              <UnmatchedLikes />
            </section>
            <NewSync onStarted={() => void load()} />
            <section data-ui="sync-jobs" aria-labelledby="sync-jobs-title">
              <h2 id="sync-jobs-title" data-ui="shelf-title">
                {t("sync.jobs")}
              </h2>
              <ul data-ui="sync-job-list">
                <For each={jobs.list} fallback={<p data-ui="setting-hint">{t("sync.noJobs")}</p>}>
                  {(job) => <JobRow job={job} onReview={() => setReviewing(job.id)} />}
                </For>
              </ul>
            </section>
          </>
        }
      >
        {(job) => <Review job={job()} onClose={() => setReviewing(null)} />}
      </Show>
    </section>
  );
}
