// "Me gusta": liked tracks, loaded by ranges, newest first.
import { onCleanup, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import LibrarySourceSwitch from "../components/LibrarySourceSwitch";
import SyncLikesButton from "../components/SyncLikesButton";
import TrackList from "../components/TrackList";
import UnmatchedLikes from "../components/UnmatchedLikes";
import { createRangeList } from "../hooks/rangeList";
import { playFromSlice } from "../hooks/trackActions";
import { t } from "../i18n";
import { ipc, type PlayContext, type TrackFilter, type TrackSort } from "../ipc";
import { onLibraryChanged } from "../stores/library";
import { slot } from "../themes/registry";

const FILTER: TrackFilter = {
  liked: true,
  downloaded: false,
  local: false,
  artist_id: null,
  album_id: null,
  text: null,
};
const SORT: TrackSort = { key: "added", descending: true };
const CONTEXT: PlayContext = { kind: "liked" };

export default function LikedView() {
  const list = createRangeList(
    () => ipc.libTracksCount(FILTER),
    (offset, limit) => ipc.libTracksRange(FILTER, SORT, offset, limit),
  );
  onMount(() => void list.reload());
  onCleanup(onLibraryChanged((e) => e.scope === "likes" && void list.reload()));

  const play = (index: number, mode: "row" | "ordered" | "shuffle") =>
    void playFromSlice(CONTEXT, list.slice, list.count(), index, mode);

  return (
    <section data-ui="view" data-view="liked">
      <Dynamic
        component={slot("PageHeader")}
        kind="playlist"
        id="liked"
        title={t("nav.liked")}
        subtitle={t("page.songs", { count: list.count() })}
        thumbUrl={null}
      >
        <Dynamic
          component={slot("Button")}
          variant="primary"
          disabled={list.count() === 0}
          onClick={() => play(0, "ordered")}
        >
          {t("page.play")}
        </Dynamic>
        <Dynamic
          component={slot("Button")}
          disabled={list.count() === 0}
          onClick={() => play(0, "shuffle")}
        >
          {t("page.shuffle")}
        </Dynamic>
        <SyncLikesButton />
        <LibrarySourceSwitch />
      </Dynamic>
      <UnmatchedLikes />
      <Show
        when={!list.loaded() || list.count() > 0}
        fallback={
          <Dynamic
            component={slot("EmptyState")}
            title={t("liked.emptyTitle")}
            message={t("liked.emptyMessage")}
          />
        }
      >
        <TrackList
          tracks={list.rows()}
          context={CONTEXT}
          label={t("nav.liked")}
          onRangeChange={list.onRange}
          loadRows={list.loadRows}
          onPlayIndex={(i) => play(i, "row")}
        />
      </Show>
    </section>
  );
}
