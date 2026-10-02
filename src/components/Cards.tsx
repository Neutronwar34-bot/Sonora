// Cards for shelf items (albums, artists, playlists, videos), shared by views.
import { useNavigate } from "@solidjs/router";
import { For, Match, Switch } from "solid-js";
import { Dynamic } from "solid-js/web";
import { playAlbum, playPlaylist, playTracks } from "../hooks/trackActions";
import { t } from "../i18n";
import {
  type AlbumSummary,
  type ArtistSummary,
  ipc,
  type PlayContext,
  type PlaylistInfo,
  type PlaylistSummary,
  type ShelfItem,
  type Track,
} from "../ipc";
import { albumKindLabel, artistNames } from "../lib/format";
import { playlistBlurb, playlistTitle } from "../lib/playlistName";
import { showToast } from "../stores/ui";
import { slot } from "../themes/registry";

export function AlbumCard(p: { album: AlbumSummary; showArtist?: boolean }) {
  const navigate = useNavigate();
  const subtitle = () =>
    [
      p.album.year,
      albumKindLabel(p.album.kind),
      p.showArtist === false ? null : artistNames(p.album),
    ]
      .filter(Boolean)
      .join(" · ");
  return (
    <Dynamic
      component={slot("AlbumCard")}
      id={p.album.id}
      title={p.album.title}
      subtitle={subtitle()}
      thumbUrl={p.album.thumbnail?.url ?? null}
      onOpen={() => navigate(`/album/${p.album.id}`)}
      onPlay={() => void playAlbum(p.album.id)}
    />
  );
}

export function ArtistCard(p: { artist: ArtistSummary }) {
  const navigate = useNavigate();
  return (
    <Dynamic
      component={slot("ArtistCard")}
      id={p.artist.id}
      title={p.artist.name}
      subtitle={p.artist.subscribers ?? t("view.artist")}
      thumbUrl={p.artist.thumbnail?.url ?? null}
      onOpen={() => navigate(`/artist/${p.artist.id}`)}
    />
  );
}

export function PlaylistCard(p: { playlist: PlaylistSummary }) {
  const navigate = useNavigate();
  return (
    <Dynamic
      component={slot("PlaylistCard")}
      id={p.playlist.id}
      title={p.playlist.title}
      subtitle={p.playlist.author ?? t("view.playlist")}
      thumbUrl={p.playlist.thumbnail?.url ?? null}
      onOpen={() => navigate(`/playlist/${p.playlist.id}`)}
      onPlay={() => void playPlaylist(p.playlist.id)}
    />
  );
}

/** A video/track shown as a card; opening it plays the list from there. */
export function TrackCard(p: { tracks: Track[]; index: number; context: PlayContext }) {
  const track = () => p.tracks[p.index];
  return (
    <Dynamic
      component={slot("AlbumCard")}
      id={track()?.video_id ?? ""}
      title={track()?.title ?? ""}
      subtitle={track() ? artistNames(track() as Track) : ""}
      thumbUrl={track()?.thumbnail?.url ?? null}
      onOpen={() => void playTracks(p.context, p.tracks, p.index)}
      onPlay={() => void playTracks(p.context, p.tracks, p.index)}
    />
  );
}

/** Cards for a mixed list of shelf items. Tracks play as an ad-hoc list. */
export function ShelfCards(p: { items: ShelfItem[] }) {
  const tracks = () => p.items.flatMap((i) => (i.type === "track" ? [i.item] : ([] as Track[])));
  return (
    <For each={p.items}>
      {(it) => (
        <Switch>
          <Match when={it.type === "album" && it.item}>{(a) => <AlbumCard album={a()} />}</Match>
          <Match when={it.type === "artist" && it.item}>{(a) => <ArtistCard artist={a()} />}</Match>
          <Match when={it.type === "playlist" && it.item}>
            {(pl) => <PlaylistCard playlist={pl()} />}
          </Match>
          <Match when={it.type === "track" && it.item}>
            {(tr) => (
              <TrackCard
                tracks={tracks()}
                index={tracks().indexOf(tr())}
                context={{ kind: "tracks" }}
              />
            )}
          </Match>
        </Switch>
      )}
    </For>
  );
}

/** Plays a library playlist (generated mixes included) from the start. */
export async function playLocalPlaylist(p: PlaylistInfo) {
  try {
    const items = await ipc.libPlaylistItems(p.id, 0, 500);
    const tracks = items.map((i) => i.track);
    if (tracks.length > 0) {
      await playTracks({ kind: "playlist", id: p.id, name: playlistTitle(p) }, tracks, 0);
    }
  } catch {
    showToast(t("errors.playFailed"), "error");
  }
}

/** A library playlist or generated mix as a card. */
export function LocalPlaylistCard(p: { playlist: PlaylistInfo }) {
  const navigate = useNavigate();
  return (
    <Dynamic
      component={slot("PlaylistCard")}
      id={p.playlist.id}
      title={playlistTitle(p.playlist)}
      subtitle={playlistBlurb(p.playlist) || t("page.songs", { count: p.playlist.track_count })}
      thumbUrl={p.playlist.thumb_url}
      onOpen={() => navigate(`/playlist/${p.playlist.id}`)}
      onPlay={() => void playLocalPlaylist(p.playlist)}
    />
  );
}
