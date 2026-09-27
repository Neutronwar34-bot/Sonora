// Playlist page: local playlists (UUID ids) or remote YouTube Music ones, which
// can be saved to the library as a local copy.
import { useNavigate, useParams } from "@solidjs/router";
import { createResource, createSignal, Match, Show, Switch } from "solid-js";
import { createStore } from "solid-js/store";
import { Dynamic } from "solid-js/web";
import TrackList from "../components/TrackList";
import { playInOrder, playShuffled, startRadio } from "../hooks/trackActions";
import { t } from "../i18n";
import { ipc, type PlayContext, type Playlist, type Track } from "../ipc";
import { formatLongDuration } from "../lib/format";
import { downloadTracks } from "../stores/downloads";
import { isLocalPlaylistId } from "../stores/library";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";
import { LoadError, LoadingPage } from "./LoadError";
import LocalPlaylist from "./LocalPlaylist";

/** Upper bound when loading every page before playing. */
const MAX_TRACKS = 5000;

function PlaylistPage(p: { playlist: Playlist }) {
  const pl = () => p.playlist;
  const [list, setList] = createStore({
    tracks: [...p.playlist.tracks] as Track[],
    continuation: p.playlist.continuation,
  });
  const [loading, setLoading] = createSignal(false);
  const context = (): PlayContext => ({ kind: "playlist", id: pl().id, name: pl().title });

  /** Loads the next page. Duplicates mean a stale token: stop paginating. */
  const loadMore = async (): Promise<boolean> => {
    const token = list.continuation;
    if (!token || loading()) return false;
    setLoading(true);
    try {
      const page = await ipc.ytmPlaylistContinuation(token);
      const seen = new Set(list.tracks.map((x) => x.video_id));
      const fresh = page.tracks.filter((x) => !seen.has(x.video_id));
      setList({
        tracks: [...list.tracks, ...fresh],
        continuation: fresh.length > 0 ? page.continuation : null,
      });
      return fresh.length > 0;
    } catch {
      return false;
    } finally {
      setLoading(false);
    }
  };

  const loadAll = async () => {
    while (list.continuation && list.tracks.length < MAX_TRACKS && (await loadMore())) {
      // keep going
    }
  };

  const navigate = useNavigate();
  const [savedId, { mutate: setSavedId }] = createResource(
    () => pl().id,
    (id) => ipc.libPlaylistFindRemote(id).catch(() => null),
  );
  const [saving, setSaving] = createSignal(false);
  const save = async () => {
    setSaving(true);
    try {
      await loadAll();
      const id = await ipc.libPlaylistImportRemote(
        pl().id,
        pl().title,
        pl().description,
        list.tracks,
      );
      setSavedId(id);
      showToast(t("playlist.savedCopy", { name: pl().title }), "success");
    } catch {
      showToast(t("errors.saveFailed"), "error");
    } finally {
      setSaving(false);
    }
  };

  const subtitle = () =>
    [
      pl().author?.name,
      t("page.songs", { count: pl().total ?? list.tracks.length }),
      formatLongDuration(list.tracks.reduce((sum, x) => sum + (x.duration_ms ?? 0), 0)),
    ]
      .filter(Boolean)
      .join(" · ");

  return (
    <>
      <Dynamic
        component={slot("PageHeader")}
        kind="playlist"
        id={pl().id}
        title={pl().title}
        subtitle={subtitle()}
        thumbUrl={pl().thumbnail?.url ?? null}
      >
        <Dynamic
          component={slot("Button")}
          variant="primary"
          disabled={list.tracks.length === 0}
          onClick={async () => {
            await loadAll();
            await playInOrder(context(), list.tracks);
          }}
        >
          {t("page.play")}
        </Dynamic>
        <Dynamic
          component={slot("Button")}
          disabled={list.tracks.length === 0}
          onClick={async () => {
            await loadAll();
            await playShuffled(context(), list.tracks);
          }}
        >
          {t("page.shuffle")}
        </Dynamic>
        <Dynamic
          component={slot("Button")}
          onClick={() =>
            void startRadio({ video_id: null, playlist_id: pl().id, params: null }, pl().title)
          }
        >
          {t("page.radio")}
        </Dynamic>
        <Dynamic
          component={slot("Button")}
          disabled={list.tracks.length === 0}
          onClick={async () => {
            await loadAll();
            await downloadTracks(list.tracks, `playlist:${pl().id}`);
          }}
        >
          {t("page.download")}
        </Dynamic>
        <Show
          when={savedId()}
          fallback={
            <Dynamic component={slot("Button")} disabled={saving()} onClick={() => void save()}>
              {t("page.save")}
            </Dynamic>
          }
        >
          {(id) => (
            <Dynamic component={slot("Button")} onClick={() => navigate(`/playlist/${id()}`)}>
              {t("page.saved")}
            </Dynamic>
          )}
        </Show>
      </Dynamic>

      <Show when={pl().description}>
        {(text) => (
          <p data-ui="description" data-collapsed>
            {text()}
          </p>
        )}
      </Show>

      <TrackList
        tracks={list.tracks}
        context={context()}
        label={pl().title}
        onEndReached={() => void loadMore()}
      />
      <Show when={loading()}>
        <Dynamic component={slot("Loading")} label={t("common.loading")} />
      </Show>
    </>
  );
}

function RemotePlaylist(p: { id: string }) {
  const [playlist, { refetch }] = createResource(() => p.id, ipc.ytmPlaylist);
  return (
    <Show
      when={!playlist.error}
      fallback={<LoadError title={t("view.playlist")} onRetry={() => void refetch()} />}
    >
      <Show when={playlist()} keyed fallback={<LoadingPage title={t("view.playlist")} />}>
        {(pl) => <PlaylistPage playlist={pl} />}
      </Show>
    </Show>
  );
}

export default function PlaylistView() {
  const params = useParams<{ id: string }>();
  return (
    <section data-ui="view" data-view="playlist">
      <Switch>
        <Match when={isLocalPlaylistId(params.id) && params.id} keyed>
          {(id) => <LocalPlaylist id={id} />}
        </Match>
        <Match when={params.id} keyed>
          {(id) => <RemotePlaylist id={id} />}
        </Match>
      </Switch>
    </section>
  );
}
