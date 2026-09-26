// Full-screen "Now playing": large cover over a blurred backdrop, track info,
// controls and what comes next. Lyrics arrive in phase 2.
import { A } from "@solidjs/router";
import { For, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { useSmoothPosition } from "../components/PlayerBar";
import { t } from "../i18n";
import { blurUrl } from "../lib/images";
import { likedIds, toggleLiked } from "../stores/library";
import { player, playerActions, position, queue } from "../stores/player";
import { slot } from "../themes/registry";

export default function NowPlayingView() {
  const state = () => player.value;
  const track = () => state()?.current?.track ?? null;
  const pos = useSmoothPosition();
  const upNext = () => {
    const q = queue.value;
    return [...(q?.next_up ?? []), ...(q?.next_from_context ?? [])].slice(0, 8);
  };

  return (
    <section data-ui="view" data-view="now-playing">
      <Show
        when={track()}
        fallback={
          <>
            <h1 data-ui="page-title">{t("nav.nowPlaying")}</h1>
            <Dynamic
              component={slot("EmptyState")}
              title={t("player.nothing")}
              message={t("nowPlaying.emptyMessage")}
            />
          </>
        }
      >
        {(tr) => (
          <div data-ui="now-playing">
            <Show when={blurUrl(tr().thumbnail?.url)}>
              {(bg) => (
                <div
                  data-ui="now-playing-backdrop"
                  aria-hidden="true"
                  style={{ "background-image": `url("${bg()}")` }}
                />
              )}
            </Show>
            <div data-ui="now-playing-cover">
              <Dynamic
                component={slot("CoverArt")}
                url={tr().thumbnail?.url ?? null}
                size={512}
                alt={tr().title}
              />
            </div>
            <div data-ui="now-playing-info">
              <p data-ui="eyebrow">{t("nav.nowPlaying")}</p>
              <h1 data-ui="now-playing-title">{tr().title}</h1>
              <p data-ui="now-playing-artists">
                <For each={tr().artists}>
                  {(a, i) => (
                    <>
                      {i() > 0 && ", "}
                      <Show when={a.id} fallback={a.name}>
                        {(id) => <A href={`/artist/${id()}`}>{a.name}</A>}
                      </Show>
                    </>
                  )}
                </For>
              </p>
              <Show when={tr().album}>
                {(album) => (
                  <p data-ui="now-playing-album">
                    <Show when={album().id} fallback={album().title}>
                      {(id) => <A href={`/album/${id()}`}>{album().title}</A>}
                    </Show>
                  </p>
                )}
              </Show>

              <Dynamic
                component={slot("ProgressBar")}
                positionMs={pos()}
                durationMs={position().durMs || state()?.duration_ms || tr().duration_ms || 0}
                bufferedMs={0}
                onSeek={playerActions.seek}
              />
              <div data-ui="now-playing-controls">
                <Dynamic
                  component={slot("ShuffleButton")}
                  active={state()?.shuffle ?? false}
                  onToggle={playerActions.toggleShuffle}
                />
                <Dynamic
                  component={slot("TransportControls")}
                  playing={state()?.status === "playing"}
                  canPrevious
                  canNext={state()?.has_next ?? false}
                  onToggle={playerActions.toggle}
                  onPrevious={playerActions.previous}
                  onNext={playerActions.next}
                />
                <Dynamic
                  component={slot("RepeatButton")}
                  mode={state()?.repeat ?? "off"}
                  onCycle={playerActions.cycleRepeat}
                />
                <Dynamic
                  component={slot("LikeButton")}
                  liked={likedIds().has(tr().video_id)}
                  onToggle={() => void toggleLiked(tr())}
                />
              </div>

              <Show when={upNext().length > 0}>
                <h2 data-ui="section-title">{t("queue.nextUp")}</h2>
                <ol data-ui="now-playing-next">
                  <For each={upNext()}>
                    {(e) => (
                      <li>
                        <span data-ui="track-title">{e.track.title}</span>
                        <span data-ui="track-artists">
                          {e.track.artists.map((a) => a.name).join(", ")}
                        </span>
                      </li>
                    )}
                  </For>
                </ol>
              </Show>
            </div>
          </div>
        )}
      </Show>
    </section>
  );
}
