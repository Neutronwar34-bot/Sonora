//! Local full-text search over the library (FTS5, see `docs/specs/library.md`).

use rusqlite::Connection;
use sonora_common::{AlbumRef, ArtistRef, Thumb, Track};

use crate::Result;
use crate::tracks::kind_from_str;

/// Turns user input into an FTS5 prefix query: `bad bun` → `"bad"* "bun"*`.
/// Quotes neutralize FTS syntax characters in user input. Plurals search
/// their stem, so "me matas" finds "Me Mata" too (T5.42).
pub fn fts_query(input: &str) -> Option<String> {
    let terms: Vec<String> = input
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"*", plural_stem(&t.to_lowercase())))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

/// "matas" → "mata", "canciones" → "cancion"; short words stay as they are.
fn plural_stem(word: &str) -> &str {
    let n = word.chars().count();
    if n >= 6
        && let Some(stem) = word.strip_suffix("ones")
    {
        return &word[..stem.len() + 2];
    }
    if n >= 4
        && word.chars().all(char::is_alphabetic)
        && let Some(stem) = word.strip_suffix('s')
    {
        return stem;
    }
    word
}

/// Maps a `tracks` row selected with [`TRACK_COLUMNS`] to a `Track`.
pub fn track_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Track> {
    let artist_names: String = r.get(2)?;
    let linked: Option<String> = r.get(10)?;
    let album_title: Option<String> = r.get(4)?;
    Ok(Track {
        video_id: r.get(0)?,
        title: r.get(1)?,
        artists: artists(&artist_names, linked.as_deref()),
        album: album_title.map(|title| AlbumRef {
            id: r.get(3).ok().flatten(),
            title,
        }),
        duration_ms: r.get::<_, Option<i64>>(5)?.map(|d| d as u64),
        thumbnail: r.get::<_, Option<String>>(6)?.map(|url| Thumb {
            url,
            width: None,
            height: None,
        }),
        kind: kind_from_str(&r.get::<_, String>(7)?),
        explicit: r.get(8)?,
        year: r.get(9)?,
    })
}

/// Rebuilds the artist list from the denormalized names plus the linked
/// artists (`id U+001F name` pairs joined by U+001E), keeping the name order.
fn artists(names: &str, linked: Option<&str>) -> Vec<ArtistRef> {
    let ids: Vec<(&str, &str)> = linked
        .unwrap_or("")
        .split('\u{1e}')
        .filter_map(|pair| pair.split_once('\u{1f}'))
        .collect();
    names
        .split(", ")
        .filter(|n| !n.is_empty())
        .map(|n| ArtistRef {
            id: ids
                .iter()
                .find(|(_, name)| *name == n)
                .map(|(id, _)| (*id).to_owned()),
            name: n.to_owned(),
        })
        .collect()
}

/// Columns for [`track_from_row`]; the query must alias `tracks` as `t`.
pub const TRACK_COLUMNS: &str = "t.id, t.title, t.artist_names, t.album_id, t.album_title, \
    t.duration_ms, t.thumb_url, t.kind, t.explicit, t.year, \
    (SELECT group_concat(a.id || char(31) || a.name, char(30)) \
       FROM track_artists ta JOIN artists a ON a.id = ta.artist_id \
      WHERE ta.track_id = t.id)";

/// Searches local tracks, best matches first (title 3, artist 2, album 1, then plays).
pub fn search_local(conn: &Connection, input: &str, limit: u32) -> Result<Vec<Track>> {
    let Some(q) = fts_query(input) else {
        return Ok(Vec::new());
    };
    let sql = format!(
        "SELECT {TRACK_COLUMNS} FROM tracks_fts
         JOIN tracks t ON t.rowid = tracks_fts.rowid
         WHERE tracks_fts MATCH ?1
         ORDER BY bm25(tracks_fts, 3.0, 2.0, 1.0), t.play_count DESC
         LIMIT ?2"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map((q, limit.min(500)), track_from_row)?;
    let mut out = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    // A line of a song: its stored lyrics (songs played with lyrics shown).
    if out.len() < limit as usize {
        for t in by_lyrics(conn, input, limit)? {
            if out.len() == limit as usize {
                break;
            }
            if !out.iter().any(|o| o.video_id == t.video_id) {
                out.push(t);
            }
        }
    }
    Ok(out)
}

/// Tracks whose stored lyrics contain `input` (three words or more, so a
/// common word doesn't list half the library).
fn by_lyrics(conn: &Connection, input: &str, limit: u32) -> Result<Vec<Track>> {
    let words: Vec<&str> = input.split_whitespace().collect();
    if words.len() < 3 {
        return Ok(Vec::new());
    }
    let phrase = words.join(" ").to_lowercase();
    let escaped: String = phrase
        .chars()
        .flat_map(|c| match c {
            '%' | '_' | '!' => vec!['!', c],
            c => vec![c],
        })
        .collect();
    let pattern = format!("%{escaped}%");
    let sql = format!(
        "SELECT {TRACK_COLUMNS} FROM lyrics l
         JOIN tracks t ON t.id = l.track_id
         WHERE lower(coalesce(l.plain, l.synced, '')) LIKE ?1 ESCAPE '!'
         ORDER BY t.play_count DESC
         LIMIT ?2"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map((pattern, limit.min(500)), track_from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

#[cfg(test)]
mod tests {
    use sonora_common::TrackKind;

    use super::*;
    use crate::Database;
    use crate::tracks::upsert_tracks;

    fn track(id: &str, title: &str, artist: &str) -> Track {
        Track {
            video_id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef {
                id: None,
                name: artist.into(),
            }],
            album: None,
            duration_ms: Some(1000),
            thumbnail: None,
            explicit: false,
            kind: TrackKind::Song,
            year: None,
        }
    }

    #[test]
    fn query_building_escapes_syntax() {
        assert_eq!(fts_query("Bad bun").as_deref(), Some("\"bad\"* \"bun\"*"));
        assert_eq!(fts_query("  \"OR\" -* ").as_deref(), Some("\"or\"*"));
        assert_eq!(fts_query("¿?"), None);
        assert_eq!(fts_query("me matas").as_deref(), Some("\"me\"* \"mata\"*"));
        assert_eq!(fts_query("canciones").as_deref(), Some("\"cancion\"*"));
        assert_eq!(fts_query("tus 22s").as_deref(), Some("\"tus\"* \"22s\"*"));
    }

    #[test]
    fn prefix_search_ranks_title_over_artist() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            upsert_tracks(
                c,
                &[
                    track("a", "Luna", "Otro"),
                    track("b", "Sol", "Luna Nueva"),
                    track("c", "Canción", "Nadie"),
                ],
            )
        })
        .unwrap();
        let ids: Vec<String> = db
            .read(|c| search_local(c, "lun", 10))
            .unwrap()
            .into_iter()
            .map(|t| t.video_id)
            .collect();
        assert_eq!(ids, ["a", "b"]);
        let accents = db.read(|c| search_local(c, "cancion", 10)).unwrap();
        assert_eq!(accents[0].title, "Canción");
        assert!(db.read(|c| search_local(c, "", 10)).unwrap().is_empty());
    }

    #[test]
    fn a_line_of_the_lyrics_finds_the_song() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            upsert_tracks(
                c,
                &[
                    track("a", "Despacito", "Luis Fonsi"),
                    track("b", "Otra", "X"),
                ],
            )?;
            crate::lyrics::put(
                c,
                "a",
                "lrclib",
                None,
                Some(
                    "Pasito a pasito, suave suavecito
Nos vamos pegando",
                ),
                None,
            )
        })
        .unwrap();
        let ids = |q: &'static str| -> Vec<String> {
            db.read(move |c| search_local(c, q, 10))
                .unwrap()
                .into_iter()
                .map(|t| t.video_id)
                .collect()
        };
        assert_eq!(ids("PASITO A PASITO"), ["a"]);
        // Two words are not enough to look in the lyrics.
        assert!(ids("pasito suave").is_empty());
    }
}
