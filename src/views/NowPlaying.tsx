// "Now playing" (T5.35, like Spotify's): a header with where the music comes
// from, a cover that never outgrows the screen (video only on request),
// title and artists, like and add-to-playlist, the controls, and below, as
// one scrolls: lyrics, what comes next (with covers) and the artist. The
// player bar hides while this screen is open. With another device playing
// (Connect), it shows and controls that device.
import { A, useNavigate } from "@solidjs/router";
import { createSignal, For, onCleanup, onMount, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import { Icon } from "../components/Icon";
import LyricsPanel from "../components/LyricsPanel";
import { ConnectWhere, useSmoothPosition } from "../components/PlayerBar";
import { contextName } from "../components/QueuePanel";
import VideoPane from "../components/VideoPane";
import { openPlaylistPicker, openTrackMenu } from "../hooks/trackActions";
import { t } from "../i18n";
import type { Track } from "../ipc";
import { artistNames } from "../lib/format";
import { blurUrl } from "../lib/images";
import { activeRemote, remoteActions, remotePosition } from "../stores/connect";
import { likedIds, toggleLiked } from "../stores/library";
import { player, playerActions, position, queue } from "../stores/player";
import { slot } from "../themes/registry";

function Artists(p: { track: Track }) {
  return (
    <For each={p.track.artists}>
      {(a, i) => (
        <>
          {i() > 0 && ", "}
          <Show when={a.id} fallback={a.name}>
            {(id) => (
              <A href={`/artist/${id()}`} data-ui="plain-link">
                {a.name}
              </A>
            )}
          </Show>
        </>
      )}
    </For>
  );
}

export default function NowPlayingView() {
  const navigate = useNavigate();
  // The cover by default; the video only while asked for on this screen.
  const [videoMode, setVideoMode] = createSignal(false);
  const remote = () => activeRemote();
  const state = () => player.value;
  const track = () => remote()?.track ?? state()?.current?.track ?? null;
  const playing = () => {
    const r = remote();
    return r ? r.playing : state()?.status === "playing";
  };
  const localPos = useSmoothPosition();
  const [tick, setTick] = createSignal(performance.now());
  const timer = setInterval(() => remote()?.playing && setTick(performance.now()), 500);
  onCleanup(() => clearInterval(timer));
  const pos = () => {
    const r = remote();
    return r ? remotePosition(r, tick()) : localPos();
  };
  const duration = () => {
    const r = remote();
    if (r) return r.duration_ms || track()?.duration_ms || 0;
    return position().durMs || state()?.duration_ms || track()?.duration_ms || 0;
  };
  // Controls go to the other device while it is the one playing.
  const act = {
    toggle: () => {
      const r = remote();
      return r ? remoteActions(r).toggle() : playerActions.toggle();
    },
    next: () => {
      const r = remote();
      return r ? remoteActions(r).next() : playerActions.next();
    },
    previous: () => {
      const r = remote();
      return r ? remoteActions(r).previous() : playerActions.previous();
    },
    seek: (ms: number) => {
      const r = remote();
      return r ? remoteActions(r).seek(ms) : playerActions.seek(ms);
    },
  };
  const upNext = () => {
    if (remote()) return [];
    const q = queue.value;
    return [...(q?.next_up ?? []), ...(q?.next_from_context ?? [])].slice(0, 12);
  };
  const from = () => (remote() ? "" : contextName(queue.value?.context));

  // The player bar hides while this screen is open (it is the player).
  onMount(() => document.documentElement.setAttribute("data-now-playing", ""));
  onCleanup(() => document.documentElement.removeAttribute("data-now-playing"));

  return (
    <section data-ui="view" data-view="now-playing">
      <Show
        when={track()}
        fallback={
          <>
            <Dynamic component={slot("PageTitle")} text={t("nav.nowPlaying")} />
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

            <header data-ui="np-header">
              <button
                type="button"
                data-ui="icon-button"
                aria-label={t("common.close")}
                title={t("common.close")}
                onClick={() => (history.length > 1 ? history.back() : navigate("/"))}
              >
                <Icon name="close" />
              </button>
              <div data-ui="np-from">
                <span data-ui="eyebrow">{from() ? t("nowPlaying.from") : t("nav.nowPlaying")}</span>
                <Show when={from()}>
                  <strong>{from()}</strong>
                </Show>
                <ConnectWhere />
              </div>
              <button
                type="button"
                data-ui="icon-button"
                aria-label={t("player.more")}
                title={t("player.more")}
                onClick={(e) => openTrackMenu(e, [tr()], { navigate })}
              >
                <Icon name="more" />
              </button>
            </header>

            <div data-ui="now-playing-cover" data-video={videoMode() || undefined}>
              <Show
                when={videoMode() && tr().kind !== "local" && !remote()}
                fallback={
                  <Dynamic
                    component={slot("CoverArt")}
                    url={tr().thumbnail?.url ?? null}
                    size={512}
                    alt={tr().title}
                  />
                }
              >
                <VideoPane
                  track={tr()}
                  fallback={() => (
                    <Dynamic
                      component={slot("CoverArt")}
                      url={tr().thumbnail?.url ?? null}
                      size={512}
                      alt={tr().title}
                    />
                  )}
                />
              </Show>
            </div>

            <div data-ui="now-playing-info">
              <div data-ui="np-title-row">
                <div data-ui="np-titles">
                  <h1 data-ui="now-playing-title">{tr().title}</h1>
                  <p data-ui="now-playing-artists">
                    <Artists track={tr()} />
                  </p>
                </div>
                <button
                  type="button"
                  data-ui="icon-button"
                  aria-label={t("menu.addToPlaylist")}
                  title={t("menu.addToPlaylist")}
                  onClick={(e) =>
                    openPlaylistPicker({ clientX: e.clientX, clientY: e.clientY }, [tr()])
                  }
                >
                  <Icon name="plus" />
                </button>
                <Dynamic
                  component={slot("LikeButton")}
                  liked={likedIds().has(tr().video_id)}
                  onToggle={() => void toggleLiked(tr())}
                />
              </div>

              <Dynamic
                component={slot("ProgressBar")}
                positionMs={pos()}
                durationMs={duration()}
                bufferedMs={0}
                onSeek={act.seek}
              />
              <div data-ui="now-playing-controls">
                <Dynamic
                  component={slot("ShuffleButton")}
                  active={state()?.shuffle ?? false}
                  onToggle={playerActions.toggleShuffle}
                />
                <Dynamic
                  component={slot("TransportControls")}
                  playing={playing()}
                  canPrevious
                  canNext={remote()?.has_next ?? state()?.has_next ?? false}
                  onToggle={act.toggle}
                  onPrevious={act.previous}
                  onNext={act.next}
                />
                <Dynamic
                  component={slot("RepeatButton")}
                  mode={state()?.repeat ?? "off"}
                  onCycle={playerActions.cycleRepeat}
                />
              </div>
              <Show when={tr().kind !== "local" && !remote()}>
                <button
                  type="button"
                  data-ui="video-toggle"
                  aria-pressed={videoMode()}
                  onClick={() => setVideoMode(!videoMode())}
                >
                  {t(videoMode() ? "video.showCover" : "video.show")}
                </button>
              </Show>
            </div>

            <div data-ui="np-sections">
              <section data-ui="np-card" aria-label={t("lyrics.title")}>
                <h2 data-ui="np-card-title">{t("lyrics.title")}</h2>
                <div data-ui="now-playing-lyrics">
                  <LyricsPanel heading={false} />
                </div>
              </section>

              <Show when={upNext().length > 0}>
                <section data-ui="np-card" aria-label={t("queue.nextUp")}>
                  <h2 data-ui="np-card-title">{t("queue.nextUp")}</h2>
                  <ol data-ui="np-next">
                    <For each={upNext()}>
                      {(e) => (
                        <li data-ui="np-next-row">
                          <Dynamic
                            component={slot("CoverArt")}
                            url={e.track.thumbnail?.url ?? null}
                            size={44}
                            alt=""
                          />
                          <span data-ui="title-stack">
                            <span data-ui="track-title">{e.track.title}</span>
                            <span data-ui="track-artists">{artistNames(e.track)}</span>
                          </span>
                        </li>
                      )}
                    </For>
                  </ol>
                </section>
              </Show>

              <Show when={tr().artists.find((a) => a.id)}>
                {(a) => (
                  <section data-ui="np-card" aria-label={t("nowPlaying.artist")}>
                    <h2 data-ui="np-card-title">{t("nowPlaying.artist")}</h2>
                    <A href={`/artist/${a().id}`} data-ui="np-artist-link">
                      {a().name}
                      <Icon name="next" size={14} />
                    </A>
                  </section>
                )}
              </Show>
            </div>
          </div>
        )}
      </Show>
    </section>
  );
}
