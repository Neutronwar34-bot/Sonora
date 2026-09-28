// Stats: minutes, top songs/artists/albums, listening habits and new artists
// for a period, all computed from local plays; plus the Wrapped cards.
import { useNavigate, useSearchParams } from "@solidjs/router";
import { createResource, createSignal, For, Show } from "solid-js";
import { Dynamic } from "solid-js/web";
import ColumnChart from "../components/ColumnChart";
import TrackList from "../components/TrackList";
import Wrapped from "../components/Wrapped";
import { type MessageKey, t } from "../i18n";
import { ipc, type StatsSummary, type TopArtist } from "../ipc";
import { artistNames } from "../lib/format";
import {
  localOffsetMinutes,
  PERIODS,
  type Period,
  peakIndex,
  periodRange,
} from "../lib/statsPeriod";
import type { CardImage } from "../lib/wrappedImage";
import { slot } from "../themes/registry";

const WEEKDAYS: MessageKey[] = [
  "stats.day.mon",
  "stats.day.tue",
  "stats.day.wed",
  "stats.day.thu",
  "stats.day.fri",
  "stats.day.sat",
  "stats.day.sun",
];

const hourName = (h: number) => `${String(h).padStart(2, "0")}:00`;
const fmt = (n: number | null) => Math.round(n ?? 0).toLocaleString();

function isPeriod(v: string | undefined): v is Period {
  return PERIODS.includes(v as Period);
}

/** The Wrapped cards of a summary, in the order they are shown. */
function buildCards(s: StatsSummary, period: Period): CardImage[] {
  const eyebrow = `${t("stats.wrapped.title")} · ${t(`stats.period.${period}`)}`;
  const cards: CardImage[] = [
    {
      eyebrow,
      title: t("stats.wrapped.minutes"),
      value: fmt(s.totals.minutes),
      lines: [
        t("stats.wrapped.minutesDetail", {
          plays: fmt(s.totals.plays),
          tracks: fmt(s.totals.tracks),
        }),
      ],
    },
  ];
  const song = s.top_tracks[0];
  if (song) {
    cards.push({
      eyebrow,
      title: t("stats.wrapped.topSong"),
      value: song.track.title,
      lines: [artistNames(song.track), t("stats.plays", { n: song.plays })],
    });
  }
  const artist = s.top_artists[0];
  if (artist) {
    cards.push({
      eyebrow,
      title: t("stats.wrapped.topArtist"),
      value: artist.name,
      lines: [t("stats.minutesOf", { n: fmt(artist.minutes) })],
    });
    cards.push({
      eyebrow,
      title: t("stats.wrapped.topArtists"),
      value: String(Math.min(5, s.top_artists.length)),
      lines: s.top_artists.slice(0, 5).map((a, i) => `${i + 1}. ${a.name}`),
    });
  }
  const hour = peakIndex(s.habits.hours);
  if (hour !== null) {
    const day = peakIndex(s.habits.weekdays);
    cards.push({
      eyebrow,
      title: t("stats.wrapped.hour"),
      value: hourName(hour),
      lines: day === null ? [] : [t("stats.wrapped.day", { day: t(WEEKDAYS[day] ?? WEEKDAYS[0]) })],
    });
  }
  if (s.discoveries.length > 0) {
    cards.push({
      eyebrow,
      title: t("stats.wrapped.discoveries"),
      value: fmt(s.discoveries.length),
      lines: s.discoveries.slice(0, 5).map((a) => a.name),
    });
  }
  if (s.habits.longest_streak > 1) {
    cards.push({
      eyebrow,
      title: t("stats.wrapped.streak"),
      value: t("stats.days", { n: s.habits.longest_streak }),
      lines: [],
    });
  }
  return cards;
}

function Tile(p: { label: string; value: string }) {
  return (
    <div data-ui="stat-tile">
      <span data-ui="stat-value">{p.value}</span>
      <span data-ui="stat-label">{p.label}</span>
    </div>
  );
}

function ArtistList(p: { title: string; artists: TopArtist[] }) {
  const navigate = useNavigate();
  return (
    <section data-ui="stats-section">
      <h2 data-ui="section-title">{p.title}</h2>
      <ol data-ui="stats-rank">
        <For each={p.artists}>
          {(a) => (
            <li>
              <Show when={a.id} fallback={<span data-ui="stats-rank-name">{a.name}</span>}>
                {(id) => (
                  <a
                    data-ui="stats-rank-name"
                    href={`/artist/${id()}`}
                    onClick={(e) => {
                      e.preventDefault();
                      navigate(`/artist/${id()}`);
                    }}
                  >
                    {a.name}
                  </a>
                )}
              </Show>
              <span data-ui="stats-rank-value">{t("stats.plays", { n: a.plays })}</span>
            </li>
          )}
        </For>
      </ol>
    </section>
  );
}

function Summary(p: { s: StatsSummary; period: Period }) {
  const navigate = useNavigate();
  const [wrapped, setWrapped] = createSignal(false);
  const s = () => p.s;
  return (
    <>
      <div data-ui="toolbar">
        <Dynamic component={slot("Button")} onClick={() => setWrapped(true)}>
          {t("stats.wrapped.open")}
        </Dynamic>
      </div>
      <div data-ui="stat-tiles">
        <Tile label={t("stats.minutes")} value={fmt(s().totals.minutes)} />
        <Tile label={t("stats.playsLabel")} value={fmt(s().totals.plays)} />
        <Tile label={t("stats.tracks")} value={fmt(s().totals.tracks)} />
        <Tile label={t("stats.artists")} value={fmt(s().totals.artists)} />
        <Tile label={t("stats.streak")} value={t("stats.days", { n: s().habits.current_streak })} />
        <Tile
          label={t("stats.longestStreak")}
          value={t("stats.days", { n: s().habits.longest_streak })}
        />
      </div>

      <div data-ui="stats-charts">
        <ColumnChart
          label={t("stats.byHour")}
          names={s().habits.hours.map((_, h) => hourName(h))}
          ticks={s().habits.hours.map((_, h) => (h % 6 === 0 ? String(h) : ""))}
          values={s().habits.hours}
          describe={(name, v) => `${name} · ${t("stats.plays", { n: v })}`}
        />
        <ColumnChart
          label={t("stats.byWeekday")}
          names={WEEKDAYS.map((k) => t(k))}
          ticks={WEEKDAYS.map((k) => t(k).slice(0, 3))}
          values={s().habits.weekdays}
          describe={(name, v) => `${name} · ${t("stats.plays", { n: v })}`}
        />
      </div>

      <section data-ui="stats-section">
        <h2 data-ui="section-title">{t("stats.topTracks")}</h2>
        <TrackList
          tracks={s().top_tracks.map((x) => x.track)}
          context={{ kind: "tracks" }}
          label={t("stats.topTracks")}
        />
      </section>

      <ArtistList title={t("stats.topArtists")} artists={s().top_artists} />

      <section data-ui="stats-section">
        <h2 data-ui="section-title">{t("stats.topAlbums")}</h2>
        <ol data-ui="stats-rank">
          <For each={s().top_albums}>
            {(a) => (
              <li>
                <Show when={a.id} fallback={<span data-ui="stats-rank-name">{a.title}</span>}>
                  {(id) => (
                    <a
                      data-ui="stats-rank-name"
                      href={`/album/${id()}`}
                      onClick={(e) => {
                        e.preventDefault();
                        navigate(`/album/${id()}`);
                      }}
                    >
                      {a.title}
                    </a>
                  )}
                </Show>
                <span data-ui="stats-rank-sub">{a.artist}</span>
                <span data-ui="stats-rank-value">{t("stats.plays", { n: a.plays })}</span>
              </li>
            )}
          </For>
        </ol>
      </section>

      <Show when={s().discoveries.length > 0}>
        <ArtistList title={t("stats.discoveries")} artists={s().discoveries} />
      </Show>

      <Wrapped
        open={wrapped()}
        cards={buildCards(s(), p.period)}
        onClose={() => setWrapped(false)}
      />
    </>
  );
}

export default function StatsView() {
  const [params, setParams] = useSearchParams<{ period?: string }>();
  const period = (): Period => (isPeriod(params.period) ? params.period : "month");
  const [summary] = createResource(period, (p) => {
    const { from, to } = periodRange(p);
    return ipc.statsSummary(from, to, localOffsetMinutes()).catch(() => null);
  });
  return (
    <section data-ui="view" data-view="stats">
      <Dynamic component={slot("PageTitle")} text={t("nav.stats")} />
      <Dynamic
        component={slot("Tabs")}
        tabs={PERIODS.map((id) => ({ id, label: t(`stats.period.${id}`) }))}
        active={period()}
        onChange={(id: string) => setParams({ period: id === "month" ? undefined : id })}
      />
      <div data-ui="tab-panel">
        <Show
          when={!summary.loading || summary.latest}
          fallback={<Dynamic component={slot("Loading")} label={t("common.loading")} />}
        >
          <Show
            when={summary.latest && summary.latest.totals.plays > 0 ? summary.latest : null}
            fallback={
              <Dynamic
                component={slot("EmptyState")}
                title={t("stats.emptyTitle")}
                message={t("stats.emptyMessage")}
              />
            }
          >
            {(s) => <Summary s={s()} period={period()} />}
          </Show>
        </Show>
      </div>
    </section>
  );
}
