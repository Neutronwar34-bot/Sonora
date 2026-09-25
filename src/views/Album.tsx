// Album page: header with play/shuffle/radio/save and the full track list.
import { A, useParams } from "@solidjs/router";
import { createResource, For, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import TrackList from "../components/TrackList";
import { playInOrder, playShuffled, startRadio } from "../hooks/trackActions";
import { t } from "../i18n";
import { type Album, ipc, type PlayContext } from "../ipc";
import { albumKindLabel, formatLongDuration } from "../lib/format";
import { download, downloadedIds } from "../stores/downloads";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";
import { LoadError, LoadingPage } from "./LoadError";

function AlbumPage(p: { album: Album }) {
  const a = () => p.album;
  const context = (): PlayContext => ({ kind: "album", id: a().id, title: a().title });
  const [saved, { mutate }] = createResource(
    () => a().id,
    (id) => ipc.libAlbumIsSaved(id).catch(() => false),
  );

  const subtitle = () =>
    [
      albumKindLabel(a().kind),
      a().year,
      t("page.songs", { count: a().tracks.length }),
      formatLongDuration(a().duration_ms),
    ]
      .filter(Boolean)
      .join(" · ");

  const toggleSave = async () => {
    const next = !saved();
    mutate(next);
    try {
      await ipc.libAlbumSetSaved(
        {
          id: a().id,
          title: a().title,
          artists: a().artists,
          year: a().year,
          kind: a().kind,
          thumbnail: a().thumbnail,
        },
        a().playlist_id,
        next,
      );
      showToast(t(next ? "album.saved" : "album.removed"), "success");
    } catch {
      mutate(!next);
    }
  };

  const allDownloaded = () =>
    a().tracks.length > 0 && a().tracks.every((x) => downloadedIds().has(x.video_id));

  const radioSeed = () => {
    const pl = a().playlist_id;
    const first = a().tracks[0];
    return pl
      ? { video_id: null, playlist_id: pl, params: null }
      : first
        ? { video_id: first.video_id, playlist_id: null, params: null }
        : null;
  };

  return (
    <>
      <Dynamic
        component={slot("PageHeader")}
        kind="album"
        title={a().title}
        subtitle={subtitle()}
        thumbUrl={a().thumbnail?.url ?? null}
        meta={
          <>
            <For each={a().artists}>
              {(artist, i) => (
                <>
                  {i() > 0 && ", "}
                  <Show when={artist.id} fallback={artist.name}>
                    {(id) => <A href={`/artist/${id()}`}>{artist.name}</A>}
                  </Show>
                </>
              )}
            </For>
          </>
        }
      >
        <Dynamic
          component={slot("Button")}
          variant="primary"
          disabled={a().tracks.length === 0}
          onClick={() => void playInOrder(context(), a().tracks)}
        >
          {t("page.play")}
        </Dynamic>
        <Dynamic
          component={slot("Button")}
          disabled={a().tracks.length === 0}
          onClick={() => void playShuffled(context(), a().tracks)}
        >
          {t("page.shuffle")}
        </Dynamic>
        <Show when={radioSeed()}>
          {(seed) => (
            <Dynamic component={slot("Button")} onClick={() => void startRadio(seed(), a().title)}>
              {t("page.radio")}
            </Dynamic>
          )}
        </Show>
        <Dynamic component={slot("Button")} onClick={() => void toggleSave()}>
          {t(saved() ? "page.saved" : "page.save")}
        </Dynamic>
        <Dynamic
          component={slot("Button")}
          disabled={allDownloaded()}
          onClick={() =>
            void download(
              a().tracks.map((track, i) => ({
                track,
                track_no: i + 1,
                album_artist: a().artists[0]?.name ?? null,
                collection: `album:${a().id}`,
              })),
            )
          }
        >
          {t(allDownloaded() ? "page.downloaded" : "page.download")}
        </Dynamic>
      </Dynamic>

      <TrackList tracks={a().tracks} context={context()} label={a().title} />

      <Show when={a().description}>
        {(text) => (
          <p data-ui="description" data-collapsed>
            {text()}
          </p>
        )}
      </Show>
    </>
  );
}

export default function AlbumView() {
  const params = useParams<{ id: string }>();
  const [album, { refetch }] = createResource(() => params.id, ipc.ytmAlbum);
  return (
    <section data-ui="view" data-view="album">
      <Show
        when={!album.error}
        fallback={<LoadError title={t("view.album")} onRetry={() => void refetch()} />}
      >
        <Show when={album()} keyed fallback={<LoadingPage title={t("view.album")} />}>
          {(a) => <AlbumPage album={a} />}
        </Show>
      </Show>
    </section>
  );
}
