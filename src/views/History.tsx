// Basic listening history: most recent plays first (full view in phase 2).
import { createResource, onCleanup, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import TrackList from "../components/TrackList";
import { t } from "../i18n";
import { ipc } from "../ipc";
import { player } from "../stores/player";
import { slot } from "../themes/registry";

const LIMIT = 500;

export default function HistoryView() {
  const [plays, { refetch }] = createResource(() => ipc.libRecentPlays(0, LIMIT).catch(() => []));
  // A new track starting means a new history row soon: refresh lazily.
  let last = player.value?.current?.track.video_id;
  const timer = setInterval(() => {
    const now = player.value?.current?.track.video_id;
    if (now !== last) {
      last = now;
      void refetch();
    }
  }, 5000);
  onCleanup(() => clearInterval(timer));

  return (
    <section data-ui="view" data-view="history">
      <h1 data-ui="page-title">{t("nav.history")}</h1>
      <Show
        when={(plays() ?? []).length > 0 || plays.loading}
        fallback={
          <Dynamic
            component={slot("EmptyState")}
            title={t("history.emptyTitle")}
            message={t("history.emptyMessage")}
          />
        }
      >
        <TrackList
          tracks={(plays() ?? []).map((p) => p.track)}
          context={{ kind: "tracks" }}
          label={t("nav.history")}
        />
      </Show>
    </section>
  );
}
