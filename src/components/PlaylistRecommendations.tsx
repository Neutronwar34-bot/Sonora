// "Recommended songs" at the end of a playlist (T5.4), like Spotify: based
// on what the playlist has, with an add button per song and "Refresh".
import { createResource, createSignal, For, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { playWithRadio } from "../hooks/trackActions";
import { t } from "../i18n";
import { ipc, type PlaylistInfo, type Track } from "../ipc";
import { artistNames } from "../lib/format";
import { addToPlaylist } from "../stores/library";
import { slot } from "../themes/registry";
import { Icon } from "./Icon";

export default function PlaylistRecommendations(p: { playlist: PlaylistInfo }) {
  const [round, setRound] = createSignal(0);
  const [added, setAdded] = createSignal<Set<string>>(new Set());
  const [songs] = createResource(
    () => ({ id: p.playlist.id, round: round(), count: p.playlist.track_count }),
    ({ id, round }) => ipc.playlistRecommendations(id, round).catch(() => [] as Track[]),
  );
  const visible = () => (songs() ?? []).filter((s) => !added().has(s.video_id));
  const add = async (track: Track) => {
    setAdded((s) => new Set(s).add(track.video_id));
    await addToPlaylist(p.playlist, [track]);
  };
  return (
    <Show when={p.playlist.track_count > 0}>
      <section data-ui="recommendations" aria-labelledby="recommendations-title">
        <div data-ui="shelf-header">
          <div>
            <h2 id="recommendations-title" data-ui="shelf-title">
              {t("recommend.title")}
            </h2>
            <p data-ui="setting-hint">{t("recommend.hint")}</p>
          </div>
          <Dynamic
            component={slot("Button")}
            variant="ghost"
            disabled={songs.loading}
            onClick={() => setRound((r) => r + 1)}
          >
            {t("recommend.refresh")}
          </Dynamic>
        </div>
        <Show
          when={!songs.loading || songs()}
          fallback={<Dynamic component={slot("Loading")} label={t("common.loading")} />}
        >
          <ul data-ui="recommend-list">
            <For each={visible()}>
              {(track) => (
                <li data-ui="recommend-row">
                  <button
                    type="button"
                    data-ui="recommend-play"
                    onClick={() => void playWithRadio(track)}
                    aria-label={t("player.play")}
                  >
                    <Dynamic
                      component={slot("CoverArt")}
                      url={track.thumbnail?.url ?? null}
                      size={40}
                      alt=""
                    />
                    <span data-ui="title-stack">
                      <span data-ui="track-title">{track.title}</span>
                      <span data-ui="track-artists">{artistNames(track)}</span>
                    </span>
                  </button>
                  <button
                    type="button"
                    data-ui="icon-button"
                    aria-label={t("recommend.add", { title: track.title })}
                    title={t("recommend.addShort")}
                    onClick={() => void add(track)}
                  >
                    <Icon name="plus" />
                  </button>
                </li>
              )}
            </For>
          </ul>
        </Show>
      </section>
    </Show>
  );
}
