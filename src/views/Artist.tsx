// Artist page: header with follow/shuffle/radio, top songs and carousels.
import { A, useParams } from "@solidjs/router";
import { createResource, createSignal, For, type JSX, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { AlbumCard, ArtistCard, PlaylistCard, TrackCard } from "../components/Cards";
import TrackList from "../components/TrackList";
import { playShuffled, playTracks, startRadio } from "../hooks/trackActions";
import { t } from "../i18n";
import { type AlbumSummary, type Artist, type BrowseLink, ipc, type PlayContext } from "../ipc";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";
import { LoadError, LoadingPage } from "./LoadError";

function Shelf(p: { title: string; when: boolean; action?: JSX.Element; children: JSX.Element }) {
  return (
    <Show when={p.when}>
      <Dynamic component={slot("ShelfRow")} title={p.title} action={p.action} layout="row">
        {p.children}
      </Dynamic>
    </Show>
  );
}

/** Album carousel that can expand to the full discography behind `link`. */
function Discography(p: { title: string; albums: AlbumSummary[]; link: BrowseLink | null }) {
  const [all, setAll] = createSignal<AlbumSummary[] | null>(null);
  const [loading, setLoading] = createSignal(false);
  const expand = async (link: BrowseLink) => {
    setLoading(true);
    try {
      setAll(await ipc.ytmArtistAlbums(link));
    } catch {
      showToast(t("errors.loadMessage"), "error");
    } finally {
      setLoading(false);
    }
  };
  return (
    <Shelf
      title={p.title}
      when={p.albums.length > 0}
      action={
        <Show when={!all() && p.link}>
          {(link) => (
            <Dynamic
              component={slot("Button")}
              variant="ghost"
              disabled={loading()}
              onClick={() => void expand(link())}
            >
              {t("page.showAll")}
            </Dynamic>
          )}
        </Show>
      }
    >
      <For each={all() ?? p.albums}>{(a) => <AlbumCard album={a} showArtist={false} />}</For>
    </Shelf>
  );
}

function ArtistPage(p: { artist: Artist }) {
  const a = () => p.artist;
  const context = (): PlayContext => ({ kind: "artist", id: a().id, name: a().name });
  const [followed, { mutate }] = createResource(
    () => a().id,
    (id) => ipc.libArtistIsFollowed(id).catch(() => false),
  );
  const [aboutOpen, setAboutOpen] = createSignal(false);

  const toggleFollow = async () => {
    const next = !followed();
    mutate(next);
    try {
      await ipc.libArtistSetFollowed(
        { id: a().id, name: a().name, subscribers: a().subscribers, thumbnail: a().thumbnail },
        next,
      );
      showToast(t(next ? "artist.followed" : "artist.unfollowed", { name: a().name }), "success");
    } catch {
      mutate(!next);
    }
  };

  const shuffle = async () => {
    const seed = a().shuffle;
    if (!seed) return void playShuffled(context(), a().top_tracks);
    try {
      const list = await ipc.ytmWatchPlaylist(seed, false);
      await playTracks(context(), list.tracks, 0);
    } catch {
      void playShuffled(context(), a().top_tracks);
    }
  };

  return (
    <>
      <Dynamic
        component={slot("PageHeader")}
        kind="artist"
        id={a().id}
        title={a().name}
        subtitle={a().subscribers ?? ""}
        thumbUrl={a().thumbnail?.url ?? null}
      >
        <Dynamic
          component={slot("Button")}
          variant="primary"
          disabled={a().top_tracks.length === 0}
          onClick={() => void shuffle()}
        >
          {t("page.shuffle")}
        </Dynamic>
        <Show when={a().radio}>
          {(seed) => (
            <Dynamic component={slot("Button")} onClick={() => void startRadio(seed(), a().name)}>
              {t("page.radio")}
            </Dynamic>
          )}
        </Show>
        <Dynamic component={slot("Button")} onClick={() => void toggleFollow()}>
          {t(followed() ? "page.following" : "page.follow")}
        </Dynamic>
      </Dynamic>

      <Show when={a().top_tracks.length > 0}>
        <div data-ui="shelf-header">
          <h2 data-ui="section-title">{t("artist.topSongs")}</h2>
          <Show when={a().songs_playlist_id}>
            {(id) => <A href={`/playlist/${id()}`}>{t("artist.allSongs")}</A>}
          </Show>
        </div>
        <TrackList
          tracks={a().top_tracks}
          context={context()}
          label={t("artist.topSongs")}
          header={false}
        />
      </Show>

      <Discography title={t("artist.albums")} albums={a().albums} link={a().albums_link} />
      <Discography title={t("artist.singles")} albums={a().singles} link={a().singles_link} />
      <Shelf title={t("artist.videos")} when={a().videos.length > 0}>
        <For each={a().videos}>
          {(_, i) => <TrackCard tracks={a().videos} index={i()} context={context()} />}
        </For>
      </Shelf>
      <Shelf title={t("artist.playlists")} when={a().playlists.length > 0}>
        <For each={a().playlists}>{(pl) => <PlaylistCard playlist={pl} />}</For>
      </Shelf>
      <Shelf title={t("artist.related")} when={a().related.length > 0}>
        <For each={a().related}>{(r) => <ArtistCard artist={r} />}</For>
      </Shelf>
      <Show when={a().description}>
        {(text) => (
          <section data-ui="shelf">
            <h2 data-ui="shelf-title">{t("artist.about")}</h2>
            <p data-ui="description" data-collapsed={!aboutOpen() || undefined}>
              {text()}
            </p>
            <Show when={!aboutOpen()}>
              <Dynamic
                component={slot("Button")}
                variant="ghost"
                onClick={() => setAboutOpen(true)}
              >
                {t("page.more")}
              </Dynamic>
            </Show>
          </section>
        )}
      </Show>
    </>
  );
}

export default function ArtistView() {
  const params = useParams<{ id: string }>();
  const [artist, { refetch }] = createResource(() => params.id, ipc.ytmArtist);
  return (
    <section data-ui="view" data-view="artist">
      <Show
        when={!artist.error}
        fallback={<LoadError title={t("view.artist")} onRetry={() => void refetch()} />}
      >
        <Show when={artist()} keyed fallback={<LoadingPage title={t("view.artist")} />}>
          {(a) => <ArtistPage artist={a} />}
        </Show>
      </Show>
    </section>
  );
}
