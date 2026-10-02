//! Release radar (docs/specs/discovery.md): releases seen on artist pages.
//! Artist pages carry only the year, so "new" means "first seen recently";
//! the first check of an artist is a baseline where only the latest release
//! of the current year counts as new.

use rusqlite::{Connection, OptionalExtension};
use sonora_common::AlbumSummary;

use crate::Result;
use crate::mixes::DAY;

/// Artists are checked again after this long.
pub const CHECK_EVERY_S: i64 = 12 * 3600;
/// Releases count as new for this long.
pub const RECENT_S: i64 = 14 * DAY;

/// Calendar year of a Unix time (UTC).
pub fn year_of(unix: i64) -> i32 {
    // Days → civil date (Howard Hinnant's algorithm), year only.
    let z = unix.div_euclid(DAY) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2)) as i32
}

/// Followed artists plus the most played ones of the last month, least
/// recently checked first, skipping those checked in the last 12 hours.
pub fn artists_to_check(conn: &Connection, now: i64, limit: usize) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "WITH top AS (
           SELECT ta.artist_id AS id FROM plays p
             JOIN track_artists ta ON ta.track_id = p.track_id AND ta.position = 0
            WHERE p.played_at >= ?1 AND p.skipped = 0
            GROUP BY ta.artist_id ORDER BY count(*) DESC LIMIT 10)
         SELECT a.id FROM artists a
          WHERE (a.followed_at IS NOT NULL OR a.id IN (SELECT id FROM top))
            AND (a.releases_checked_at IS NULL OR a.releases_checked_at < ?2)
            AND a.id LIKE 'UC%'
          ORDER BY coalesce(a.releases_checked_at, 0), a.id
          LIMIT ?3",
    )?;
    let rows = stmt.query_map((now - 30 * DAY, now - CHECK_EVERY_S, limit as i64), |r| {
        r.get(0)
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Stores what an artist page shows (`releases` newest first). Returns the
/// releases seen for the first time since an earlier check (to announce
/// them); the very first check of an artist announces nothing.
pub fn record(
    conn: &mut Connection,
    artist_id: &str,
    releases: &[AlbumSummary],
    now: i64,
) -> Result<Vec<AlbumSummary>> {
    let tx = conn.transaction()?;
    let checked: Option<Option<i64>> = tx
        .prepare_cached("SELECT releases_checked_at FROM artists WHERE id = ?1")?
        .query_row([artist_id], |r| r.get(0))
        .optional()?;
    let first_check = !matches!(checked, Some(Some(_)));
    let mut fresh = Vec::new();
    let this_year = year_of(now);
    {
        let mut insert = tx.prepare_cached(
            "INSERT OR IGNORE INTO artist_releases (artist_id, album_id, data, first_seen_at)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (i, r) in releases.iter().enumerate() {
            let seen =
                if !first_check || (i == 0 && r.year.is_some_and(|y| i32::from(y) == this_year)) {
                    now
                } else {
                    0
                };
            let added = insert.execute((artist_id, &r.id, serde_json::to_string(r)?, seen))?;
            if added > 0 && !first_check {
                fresh.push(r.clone());
            }
        }
    }
    tx.execute(
        "UPDATE artists SET releases_checked_at = ?2 WHERE id = ?1",
        (artist_id, now),
    )?;
    tx.commit()?;
    Ok(fresh)
}

/// Releases first seen since `since`, newest first (one row per album).
pub fn recent(conn: &Connection, since: i64) -> Result<Vec<AlbumSummary>> {
    let mut stmt = conn.prepare_cached(
        "SELECT data FROM artist_releases WHERE first_seen_at >= ?1 AND first_seen_at > 0
          GROUP BY album_id ORDER BY max(first_seen_at) DESC, album_id",
    )?;
    let rows = stmt.query_map([since], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for data in rows {
        if let Ok(a) = serde_json::from_str(&data?) {
            out.push(a);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use sonora_common::ArtistSummary;

    use super::*;
    use crate::Database;
    use crate::collection::set_artist_followed;

    fn album(id: &str, year: u16) -> AlbumSummary {
        AlbumSummary {
            id: id.into(),
            title: id.into(),
            artists: vec![],
            year: Some(year),
            kind: None,
            thumbnail: None,
        }
    }

    #[test]
    fn years() {
        assert_eq!(year_of(0), 1970);
        assert_eq!(year_of(1_760_000_000), 2025);
        assert_eq!(year_of(1_735_689_599), 2024); // 2024-12-31 23:59:59
        assert_eq!(year_of(1_735_689_600), 2025);
    }

    #[test]
    fn baseline_then_new_releases() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        let now = 1_760_000_000; // 2025
        let artist = ArtistSummary {
            id: "UCa".into(),
            name: "A".into(),
            subscribers: None,
            thumbnail: None,
        };
        db.write_blocking(move |c| set_artist_followed(c, &artist, true))
            .unwrap();
        assert_eq!(
            db.read(move |c| artists_to_check(c, now, 20)).unwrap(),
            ["UCa"]
        );
        let fresh = db
            .write_blocking(move |c| {
                record(c, "UCa", &[album("new25", 2025), album("old", 2019)], now)
            })
            .unwrap();
        // The first check sets a baseline: nothing to announce.
        assert!(fresh.is_empty());
        // Baseline: only this year's latest counts.
        let r = db.read(move |c| recent(c, now - RECENT_S)).unwrap();
        assert_eq!(
            r.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            ["new25"]
        );
        // Checked recently: not due.
        assert!(
            db.read(move |c| artists_to_check(c, now + 3600, 20))
                .unwrap()
                .is_empty()
        );
        // Next check finds a new single.
        let later = now + CHECK_EVERY_S + 1;
        let fresh = db
            .write_blocking(move |c| {
                record(
                    c,
                    "UCa",
                    &[album("single", 2025), album("new25", 2025)],
                    later,
                )
            })
            .unwrap();
        assert_eq!(
            fresh.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            ["single"]
        );
        let r = db.read(move |c| recent(c, later - RECENT_S)).unwrap();
        assert_eq!(
            r.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            ["single", "new25"]
        );
        // Two weeks later nothing is new any more.
        assert!(
            db.read(move |c| recent(c, later + RECENT_S + 1 - RECENT_S))
                .unwrap()
                .is_empty()
        );
    }
}
