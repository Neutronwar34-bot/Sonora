//! Range queries over library tracks for virtualized lists: the interface asks
//! for `count` once and then for windows of rows (`tracks_range`).

use rusqlite::Connection;
use rusqlite::types::Value as SqlValue;
use serde::{Deserialize, Serialize};
use sonora_common::Track;
use specta::Type;

use crate::Result;
use crate::search::{TRACK_COLUMNS, fts_query, track_from_row};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct TrackFilter {
    #[serde(default)]
    pub liked: bool,
    #[serde(default)]
    pub downloaded: bool,
    #[serde(default)]
    pub local: bool,
    pub artist_id: Option<String>,
    pub album_id: Option<String>,
    /// Free text, matched with FTS5 prefixes.
    pub text: Option<String>,
    /// With `liked`: only likes from this origin (`origins::YTM`, …).
    #[serde(default)]
    pub origin: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TrackSortKey {
    /// Date added (for the liked filter: date liked).
    #[default]
    Added,
    Title,
    Artist,
    Album,
    Duration,
    Plays,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct TrackSort {
    pub key: TrackSortKey,
    #[serde(default)]
    pub descending: bool,
}

/// `WHERE` clause and its parameters for `filter`.
fn where_clause(filter: &TrackFilter) -> (String, Vec<SqlValue>) {
    let mut conds = Vec::new();
    let mut params = Vec::new();
    if filter.liked {
        conds.push("t.liked_at IS NOT NULL".to_owned());
        if let Some(origin) = &filter.origin {
            params.push(SqlValue::Text(origin.clone()));
            conds.push(crate::origins::condition(
                crate::origins::LIKE,
                "t.id",
                params.len(),
            ));
        }
    }
    if filter.downloaded {
        conds.push("t.download_path IS NOT NULL".to_owned());
    }
    if filter.local {
        conds.push("t.local_path IS NOT NULL".to_owned());
    }
    if let Some(id) = &filter.artist_id {
        params.push(SqlValue::Text(id.clone()));
        conds.push(format!(
            "t.id IN (SELECT track_id FROM track_artists WHERE artist_id = ?{})",
            params.len()
        ));
    }
    if let Some(id) = &filter.album_id {
        params.push(SqlValue::Text(id.clone()));
        conds.push(format!("t.album_id = ?{}", params.len()));
    }
    if let Some(q) = filter.text.as_deref().and_then(fts_query) {
        params.push(SqlValue::Text(q));
        conds.push(format!(
            "t.rowid IN (SELECT rowid FROM tracks_fts WHERE tracks_fts MATCH ?{})",
            params.len()
        ));
    }
    let sql = if conds.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", conds.join(" AND "))
    };
    (sql, params)
}

fn order_clause(filter: &TrackFilter, sort: TrackSort) -> String {
    let dir = if sort.descending { "DESC" } else { "ASC" };
    let col = match sort.key {
        TrackSortKey::Added if filter.liked => "t.liked_at",
        TrackSortKey::Added => "t.added_at",
        TrackSortKey::Title => "t.title COLLATE NOCASE",
        TrackSortKey::Artist => "t.artist_names COLLATE NOCASE",
        TrackSortKey::Album => "t.album_title COLLATE NOCASE",
        TrackSortKey::Duration => "t.duration_ms",
        TrackSortKey::Plays => "t.play_count",
    };
    // Stable order across pages: tie-break by rowid.
    format!("ORDER BY {col} {dir}, t.rowid {dir}")
}

pub fn tracks_count(conn: &Connection, filter: &TrackFilter) -> Result<u32> {
    let (w, params) = where_clause(filter);
    let sql = format!("SELECT count(*) FROM tracks t {w}");
    Ok(conn
        .prepare_cached(&sql)?
        .query_row(rusqlite::params_from_iter(params), |r| r.get(0))?)
}

/// Rows `offset..offset + limit` of the filtered, sorted library.
pub fn tracks_range(
    conn: &Connection,
    filter: &TrackFilter,
    sort: TrackSort,
    offset: u32,
    limit: u32,
) -> Result<Vec<Track>> {
    let (w, mut params) = where_clause(filter);
    params.push(SqlValue::Integer(i64::from(limit.min(1000))));
    params.push(SqlValue::Integer(i64::from(offset)));
    let n = params.len();
    let order = order_clause(filter, sort);
    // Page over bare rowids first, then build full rows (with the artist
    // subquery) for those rows only: sorting full rows would evaluate the
    // subquery for the whole library.
    let sql = format!(
        "SELECT {TRACK_COLUMNS} FROM (SELECT t.rowid AS rid FROM tracks t {w} {order}
                                     LIMIT ?{} OFFSET ?{n}) page
         JOIN tracks t ON t.rowid = page.rid
         {order}",
        n - 1
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(params), track_from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[cfg(test)]
mod tests {
    use sonora_common::{AlbumRef, ArtistRef, TrackKind};

    use super::*;
    use crate::Database;
    use crate::likes::set_liked;
    use crate::tracks::upsert_tracks;

    pub(crate) fn track(i: usize) -> Track {
        Track {
            video_id: format!("v{i:05}"),
            title: format!("Song {i:05}"),
            artists: vec![ArtistRef {
                id: Some(format!("UC{}", i % 7)),
                name: format!("Artist {}", i % 7),
            }],
            album: Some(AlbumRef {
                id: Some(format!("MPRE{}", i % 11)),
                title: format!("Album {}", i % 11),
            }),
            duration_ms: Some(100_000 + i as u64),
            thumbnail: None,
            explicit: false,
            kind: TrackKind::Song,
            year: None,
        }
    }

    #[test]
    fn filters_sorts_and_pages() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        let tracks: Vec<Track> = (0..50).map(track).collect();
        db.write_blocking(move |c| {
            upsert_tracks(c, &tracks)?;
            for i in [3, 10, 20] {
                set_liked(c, &track(i), true)?;
            }
            Ok(())
        })
        .unwrap();

        let all = TrackFilter::default();
        assert_eq!(db.read(|c| tracks_count(c, &all)).unwrap(), 50);
        let by_title = TrackSort {
            key: TrackSortKey::Title,
            descending: true,
        };
        let page = db.read(|c| tracks_range(c, &all, by_title, 10, 5)).unwrap();
        assert_eq!(page.len(), 5);
        assert_eq!(page[0].title, "Song 00039");
        // Artist ids come back from track_artists.
        assert_eq!(page[0].artists[0].id.as_deref(), Some("UC4"));

        let liked = TrackFilter {
            liked: true,
            ..Default::default()
        };
        assert_eq!(db.read(|c| tracks_count(c, &liked)).unwrap(), 3);

        let artist = TrackFilter {
            artist_id: Some("UC0".into()),
            text: Some("song 0004".into()),
            ..Default::default()
        };
        let ids: Vec<String> = db
            .read(|c| tracks_range(c, &artist, TrackSort::default(), 0, 100))
            .unwrap()
            .into_iter()
            .map(|t| t.video_id)
            .collect();
        assert_eq!(ids, ["v00042", "v00049"]);
    }
}
