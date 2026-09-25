//! Saved albums and followed artists.

use rusqlite::{Connection, OptionalExtension};
use sonora_common::cache::unix_now;
use sonora_common::{AlbumKind, AlbumSummary, ArtistRef, ArtistSummary, Thumb};

use crate::Result;

fn kind_str(kind: Option<AlbumKind>) -> Option<&'static str> {
    kind.map(|k| match k {
        AlbumKind::Album => "album",
        AlbumKind::Ep => "ep",
        AlbumKind::Single => "single",
    })
}

/// Saves (or un-saves) an album, storing its metadata so the library can list
/// it without the network.
pub fn set_album_saved(
    conn: &Connection,
    album: &AlbumSummary,
    playlist_id: Option<&str>,
    saved: bool,
) -> Result<()> {
    let now = unix_now();
    let names = album
        .artists
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    conn.prepare_cached(
        "INSERT INTO albums (id, title, artist_names, year, kind, thumb_url, playlist_id,
                             saved_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(id) DO UPDATE SET
           title = excluded.title, artist_names = excluded.artist_names,
           year = COALESCE(excluded.year, albums.year),
           kind = COALESCE(excluded.kind, albums.kind),
           thumb_url = COALESCE(excluded.thumb_url, albums.thumb_url),
           playlist_id = COALESCE(excluded.playlist_id, albums.playlist_id),
           saved_at = excluded.saved_at, updated_at = excluded.updated_at",
    )?
    .execute((
        &album.id,
        &album.title,
        &names,
        album.year,
        kind_str(album.kind),
        album.thumbnail.as_ref().map(|t| t.url.as_str()),
        playlist_id,
        saved.then_some(now),
        now,
    ))?;
    Ok(())
}

pub fn is_album_saved(conn: &Connection, id: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT saved_at IS NOT NULL FROM albums WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?
        .unwrap_or(false))
}

/// Follows (or unfollows) an artist.
pub fn set_artist_followed(
    conn: &Connection,
    artist: &ArtistSummary,
    followed: bool,
) -> Result<()> {
    let now = unix_now();
    conn.prepare_cached(
        "INSERT INTO artists (id, name, thumb_url, followed_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(id) DO UPDATE SET
           name = excluded.name, thumb_url = COALESCE(excluded.thumb_url, artists.thumb_url),
           followed_at = excluded.followed_at, updated_at = excluded.updated_at",
    )?
    .execute((
        &artist.id,
        &artist.name,
        artist.thumbnail.as_ref().map(|t| t.url.as_str()),
        followed.then_some(now),
        now,
    ))?;
    Ok(())
}

pub fn is_artist_followed(conn: &Connection, id: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT followed_at IS NOT NULL FROM artists WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?
        .unwrap_or(false))
}

fn thumb(url: Option<String>) -> Option<Thumb> {
    url.map(|url| Thumb {
        url,
        width: None,
        height: None,
    })
}

fn kind_from(s: Option<String>) -> Option<AlbumKind> {
    match s.as_deref() {
        Some("album") => Some(AlbumKind::Album),
        Some("ep") => Some(AlbumKind::Ep),
        Some("single") => Some(AlbumKind::Single),
        _ => None,
    }
}

/// Saved albums, most recently saved first.
pub fn saved_albums(conn: &Connection) -> Result<Vec<AlbumSummary>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, title, artist_names, year, kind, thumb_url FROM albums
         WHERE saved_at IS NOT NULL ORDER BY saved_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        let names: String = r.get(2)?;
        Ok(AlbumSummary {
            id: r.get(0)?,
            title: r.get(1)?,
            artists: names
                .split(", ")
                .filter(|n| !n.is_empty())
                .map(|n| ArtistRef {
                    id: None,
                    name: n.to_owned(),
                })
                .collect(),
            year: r.get(3)?,
            kind: kind_from(r.get(4)?),
            thumbnail: thumb(r.get(5)?),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Followed artists, alphabetically.
pub fn followed_artists(conn: &Connection) -> Result<Vec<ArtistSummary>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, thumb_url FROM artists
         WHERE followed_at IS NOT NULL ORDER BY name COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(ArtistSummary {
            id: r.get(0)?,
            name: r.get(1)?,
            subscribers: None,
            thumbnail: thumb(r.get(2)?),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;

    #[test]
    fn save_and_follow_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        let album = AlbumSummary {
            id: "MPREb_x".into(),
            title: "Disco".into(),
            artists: vec![ArtistRef {
                id: Some("UC1".into()),
                name: "A".into(),
            }],
            year: Some(2020),
            kind: Some(AlbumKind::Ep),
            thumbnail: None,
        };
        let artist = ArtistSummary {
            id: "UC1".into(),
            name: "A".into(),
            subscribers: None,
            thumbnail: None,
        };
        assert!(!db.read(|c| is_album_saved(c, "MPREb_x")).unwrap());
        db.write_blocking(move |c| {
            set_album_saved(c, &album, Some("OLAK1"), true)?;
            set_artist_followed(c, &artist, true)?;
            assert!(is_album_saved(c, "MPREb_x")?);
            assert!(is_artist_followed(c, "UC1")?);
            assert_eq!(saved_albums(c)?[0].kind, Some(AlbumKind::Ep));
            assert_eq!(followed_artists(c)?[0].name, "A");
            set_album_saved(c, &album, None, false)?;
            set_artist_followed(c, &artist, false)
        })
        .unwrap();
        assert!(!db.read(|c| is_album_saved(c, "MPREb_x")).unwrap());
        assert!(!db.read(|c| is_artist_followed(c, "UC1")).unwrap());
        // Metadata stays for the library even after un-saving.
        let pl: Option<String> = db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT playlist_id FROM albums WHERE id = 'MPREb_x'",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(pl.as_deref(), Some("OLAK1"));
    }
}
