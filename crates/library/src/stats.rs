//! Listening statistics and "Wrapped" (docs/specs/discovery.md): plain SQL
//! over `plays` for a period. Times are Unix seconds; hours and days are
//! local, from the offset the UI passes (minutes east of UTC).

use std::collections::BTreeSet;

use rusqlite::Connection;
use serde::Serialize;
use sonora_common::Track;
use specta::Type;

use crate::Result;
use crate::search::{TRACK_COLUMNS, track_from_row};

/// A listen counts once it lasted this long (skips and accidental clicks don't).
const MIN_LISTEN_MS: i64 = 30_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Type)]
pub struct Totals {
    pub minutes: f64,
    pub plays: u32,
    pub tracks: u32,
    pub artists: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct TopTrack {
    pub track: Track,
    pub plays: u32,
    pub minutes: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct TopArtist {
    pub id: Option<String>,
    pub name: String,
    pub plays: u32,
    pub minutes: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct TopAlbum {
    pub id: Option<String>,
    pub title: String,
    pub artist: String,
    pub thumbnail: Option<String>,
    pub plays: u32,
    pub minutes: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Type)]
pub struct Habits {
    /// Listens per local hour (0–23).
    pub hours: Vec<u32>,
    /// Listens per weekday, Monday first.
    pub weekdays: Vec<u32>,
    /// Longest run of consecutive days with listens in the period.
    pub longest_streak: u32,
    /// Days in a row up to the end of the period (0 if that day had none).
    pub current_streak: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Type)]
pub struct Summary {
    pub from: i64,
    pub to: i64,
    pub totals: Totals,
    pub top_tracks: Vec<TopTrack>,
    pub top_artists: Vec<TopArtist>,
    pub top_albums: Vec<TopAlbum>,
    pub habits: Habits,
    /// Artists heard for the first time in this period.
    pub discoveries: Vec<TopArtist>,
}

/// Local day number (days since the epoch in the user's time zone).
fn local_day(ts: i64, offset_min: i32) -> i64 {
    (ts + i64::from(offset_min) * 60).div_euclid(86_400)
}

/// Longest run of consecutive days, and the run that ends on `last_day`.
fn streaks(days: &BTreeSet<i64>, last_day: i64) -> (u32, u32) {
    let (mut longest, mut run, mut prev) = (0u32, 0u32, None::<i64>);
    for &d in days {
        run = if prev == Some(d - 1) { run + 1 } else { 1 };
        longest = longest.max(run);
        prev = Some(d);
    }
    let mut current = 0;
    let mut d = last_day;
    while days.contains(&d) {
        current += 1;
        d -= 1;
    }
    (longest, current)
}

fn artists_query(extra: &str) -> String {
    // Linked artists when known; otherwise the first name of `artist_names`.
    format!(
        "WITH p AS (
           SELECT track_id, played_ms FROM plays
            WHERE played_at >= ?1 AND played_at < ?2 AND played_ms >= {MIN_LISTEN_MS}
         ),
         pa AS (
           SELECT a.id AS id, a.name AS name, p.played_ms AS ms FROM p
             JOIN track_artists ta ON ta.track_id = p.track_id AND ta.position = 0
             JOIN artists a ON a.id = ta.artist_id
           UNION ALL
           SELECT NULL, trim(substr(t.artist_names, 1,
                    CASE WHEN instr(t.artist_names, ',') > 0
                         THEN instr(t.artist_names, ',') - 1 ELSE length(t.artist_names) END)),
                  p.played_ms
             FROM p JOIN tracks t ON t.id = p.track_id
            WHERE NOT EXISTS (SELECT 1 FROM track_artists ta WHERE ta.track_id = p.track_id)
         )
         SELECT id, name, count(*) AS n, sum(ms) / 60000.0 FROM pa
          WHERE name <> '' {extra}
          GROUP BY coalesce(id, lower(name)) ORDER BY n DESC, name LIMIT ?3"
    )
}

/// Everything the Stats view shows for `[from, to)`.
pub fn summary(conn: &Connection, from: i64, to: i64, offset_min: i32) -> Result<Summary> {
    let totals = conn
        .prepare_cached(&format!(
            "SELECT coalesce(sum(p.played_ms), 0) / 60000.0, count(*), count(DISTINCT p.track_id),
                    count(DISTINCT coalesce(ta.artist_id, lower(t.artist_names)))
               FROM plays p JOIN tracks t ON t.id = p.track_id
               LEFT JOIN track_artists ta ON ta.track_id = p.track_id AND ta.position = 0
              WHERE p.played_at >= ?1 AND p.played_at < ?2 AND p.played_ms >= {MIN_LISTEN_MS}"
        ))?
        .query_row((from, to), |r| {
            Ok(Totals {
                minutes: r.get(0)?,
                plays: r.get(1)?,
                tracks: r.get(2)?,
                artists: r.get(3)?,
            })
        })?;

    let top_tracks = {
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT {TRACK_COLUMNS}, x.n, x.minutes FROM
               (SELECT track_id, count(*) AS n, sum(played_ms) / 60000.0 AS minutes FROM plays
                 WHERE played_at >= ?1 AND played_at < ?2 AND played_ms >= {MIN_LISTEN_MS}
                 GROUP BY track_id ORDER BY n DESC, minutes DESC LIMIT 50) x
               JOIN tracks t ON t.id = x.track_id
              ORDER BY x.n DESC, x.minutes DESC"
        ))?;
        let rows = stmt.query_map((from, to), |r| {
            Ok(TopTrack {
                track: track_from_row(r)?,
                plays: r.get(11)?,
                minutes: r.get(12)?,
            })
        })?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };

    let artist_row = |r: &rusqlite::Row<'_>| {
        Ok(TopArtist {
            id: r.get(0)?,
            name: r.get(1)?,
            plays: r.get(2)?,
            minutes: r.get(3)?,
        })
    };
    let top_artists = conn
        .prepare_cached(&artists_query(""))?
        .query_map((from, to, 20), artist_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let top_albums = conn
        .prepare_cached(&format!(
            "SELECT t.album_id, t.album_title,
                    trim(substr(t.artist_names, 1, CASE WHEN instr(t.artist_names, ',') > 0
                      THEN instr(t.artist_names, ',') - 1 ELSE length(t.artist_names) END)),
                    max(t.thumb_url), count(*) AS n, sum(p.played_ms) / 60000.0
               FROM plays p JOIN tracks t ON t.id = p.track_id
              WHERE p.played_at >= ?1 AND p.played_at < ?2 AND p.played_ms >= {MIN_LISTEN_MS}
                AND coalesce(t.album_title, '') <> ''
              GROUP BY coalesce(t.album_id, lower(t.album_title))
              ORDER BY n DESC LIMIT 20"
        ))?
        .query_map((from, to), |r| {
            Ok(TopAlbum {
                id: r.get(0)?,
                title: r.get(1)?,
                artist: r.get(2)?,
                thumbnail: r.get(3)?,
                plays: r.get(4)?,
                minutes: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    // Habits from the listen times (one pass, in Rust: local time needs the offset).
    let mut hours = vec![0u32; 24];
    let mut weekdays = vec![0u32; 7];
    let mut days = BTreeSet::new();
    {
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT played_at FROM plays
              WHERE played_at >= ?1 AND played_at < ?2 AND played_ms >= {MIN_LISTEN_MS}"
        ))?;
        let times = stmt.query_map((from, to), |r| r.get::<_, i64>(0))?;
        for ts in times {
            let local = ts? + i64::from(offset_min) * 60;
            let day = local.div_euclid(86_400);
            hours[(local.rem_euclid(86_400) / 3600) as usize] += 1;
            // 1970-01-01 was a Thursday: Monday-first index = (day + 3) % 7.
            weekdays[(day + 3).rem_euclid(7) as usize] += 1;
            days.insert(day);
        }
    }
    let (longest_streak, current_streak) = streaks(&days, local_day(to - 1, offset_min));

    // First listen ever inside the period.
    let discoveries = conn
        .prepare_cached(&artists_query(
            "AND coalesce(id, lower(name)) NOT IN (
               SELECT coalesce(ta.artist_id, lower(trim(substr(t.artist_names, 1,
                        CASE WHEN instr(t.artist_names, ',') > 0
                             THEN instr(t.artist_names, ',') - 1 ELSE length(t.artist_names) END))))
                 FROM plays op JOIN tracks t ON t.id = op.track_id
                 LEFT JOIN track_artists ta ON ta.track_id = op.track_id AND ta.position = 0
                WHERE op.played_at < ?1 AND op.played_ms >= 30000)",
        ))?
        .query_map((from, to, 20), artist_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    Ok(Summary {
        from,
        to,
        totals,
        top_tracks,
        top_artists,
        top_albums,
        habits: Habits {
            hours,
            weekdays,
            longest_streak,
            current_streak,
        },
        discoveries,
    })
}

#[cfg(test)]
mod tests {
    use sonora_common::{ArtistRef, TrackKind};

    use super::*;
    use crate::Database;
    use crate::tracks::{Play, record_play};

    fn track(id: &str, artist: &str, album: &str) -> Track {
        Track {
            video_id: id.into(),
            title: format!("Song {id}"),
            artists: vec![ArtistRef {
                id: Some(format!("UC{artist}")),
                name: artist.into(),
            }],
            album: Some(sonora_common::AlbumRef {
                id: Some(format!("MPRE{album}")),
                title: album.into(),
            }),
            duration_ms: Some(200_000),
            thumbnail: None,
            explicit: false,
            kind: TrackKind::Song,
            year: None,
        }
    }

    fn play(c: &mut Connection, t: &Track, at: i64, ms: u64) {
        record_play(
            c,
            &Play {
                track: t.clone(),
                played_ms: ms,
                skipped: false,
                context: None,
                played_at: at,
            },
        )
        .unwrap();
    }

    const DAY: i64 = 86_400;
    /// Monday 2026-09-21 00:00 UTC.
    const MONDAY: i64 = 1_789_948_800;

    #[test]
    fn streaks_count_consecutive_days() {
        let days: BTreeSet<i64> = [1, 2, 3, 5, 6, 9, 10, 11, 12].into_iter().collect();
        assert_eq!(streaks(&days, 12), (4, 4));
        assert_eq!(streaks(&days, 13), (4, 0));
        assert_eq!(streaks(&BTreeSet::new(), 3), (0, 0));
    }

    #[test]
    fn summary_counts_tops_habits_and_discoveries() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            let a = track("a", "Queen", "Opera");
            let b = track("b", "Queen", "Opera");
            let n = track("n", "Nena", "Balloons");
            // Before the period: Queen is already known.
            play(c, &a, MONDAY - 10 * DAY, 200_000);
            // The period: Monday to Wednesday at 20:00 UTC.
            for d in 0..3 {
                play(c, &a, MONDAY + d * DAY + 20 * 3600, 200_000);
            }
            play(c, &b, MONDAY + 20 * 3600 + 300, 120_000);
            play(c, &n, MONDAY + DAY + 9 * 3600, 180_000);
            // A skip does not count.
            play(c, &n, MONDAY + DAY + 9 * 3600 + 200, 5_000);

            let s = summary(c, MONDAY, MONDAY + 7 * DAY, 0)?;
            assert_eq!(s.totals.plays, 5);
            assert_eq!(s.totals.tracks, 3);
            assert_eq!(s.totals.artists, 2);
            assert!((s.totals.minutes - (3.0 * 200.0 + 120.0 + 180.0) / 60.0).abs() < 1e-9);
            assert_eq!(s.top_tracks[0].track.video_id, "a");
            assert_eq!(s.top_tracks[0].plays, 3);
            assert_eq!(s.top_artists[0].name, "Queen");
            assert_eq!(s.top_artists[0].plays, 4);
            assert_eq!(s.top_albums[0].title, "Opera");
            assert_eq!(s.habits.hours[20], 4);
            assert_eq!(s.habits.hours[9], 1);
            assert_eq!(s.habits.weekdays[0], 2, "two on Monday");
            assert_eq!(s.habits.longest_streak, 3);
            assert_eq!(
                s.habits.current_streak, 0,
                "the week ends on Sunday, no listen then"
            );
            // Nena is new this period; Queen was heard before.
            let found: Vec<_> = s.discoveries.iter().map(|a| a.name.as_str()).collect();
            assert_eq!(found, ["Nena"]);

            // Local time: at UTC−5 the 20:00 listens happen at 15:00.
            let local = summary(c, MONDAY, MONDAY + 7 * DAY, -300)?;
            assert_eq!(local.habits.hours[15], 4);
            Ok(())
        })
        .unwrap();
    }
}
