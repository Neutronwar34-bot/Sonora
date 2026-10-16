//! What the listener likes (T5.9/T5.10): artists weighted by recent plays,
//! likes and follows, and genres from their MusicBrainz tags. Feeds "For
//! you", the genre order in Explore and Sonora's own genre mixes.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension};

use crate::Result;
use crate::mixes::{self, DAY, WINDOW_DAYS};

/// One artist and how much the listener cares about them.
#[derive(Debug, Clone, PartialEq)]
pub struct ArtistTaste {
    pub id: String,
    pub name: String,
    pub score: f64,
}

/// A like counts this much (plays are recency-weighted counts).
const LIKE_WEIGHT: f64 = 0.5;
/// Likes of one artist stop adding after this many.
const LIKES_CAP: f64 = 20.0;
/// Following an artist counts this much.
const FOLLOW_WEIGHT: f64 = 3.0;

/// Songs the listener already has: liked or in one of their own playlists
/// (not Sonora's generated ones), as (id, title, artist names).
pub fn owned_songs(conn: &Connection) -> Result<Vec<(String, String, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, title, artist_names FROM tracks
          WHERE liked_at IS NOT NULL
             OR id IN (SELECT pi.track_id FROM playlist_items pi
                         JOIN playlists p ON p.id = pi.playlist_id
                        WHERE p.system_kind IS NULL)",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// What the listener plays on other services (Spotify's most played
/// artists): app_state, JSON. Read by `artist_affinity`.
pub const EXTERNAL_KEY: &str = "taste.external";

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ExternalTaste {
    /// Unix seconds of the last fetch.
    pub fetched_at: i64,
    /// (artist name, weight), on the same scale as likes and follows.
    pub artists: Vec<(String, f64)>,
}

pub fn external(conn: &Connection) -> Result<ExternalTaste> {
    Ok(crate::app_state::get(conn, EXTERNAL_KEY)?
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

pub fn save_external(conn: &Connection, taste: &ExternalTaste) -> Result<()> {
    let json = serde_json::to_string(taste).unwrap_or_default();
    crate::app_state::set(conn, EXTERNAL_KEY, &json)
}

/// Artists by affinity, highest first: recent plays (recency-weighted,
/// skips subtract), likes, follows and what other services say the
/// listener plays most.
pub fn artist_affinity(conn: &Connection, now: i64) -> Result<Vec<ArtistTaste>> {
    let plays = mixes::plays_since(conn, now - WINDOW_DAYS * DAY)?;
    let mut names: HashMap<String, String> = plays
        .iter()
        .map(|p| (p.artist.clone(), p.artist_name.clone()))
        .collect();
    let mut score: HashMap<String, f64> = mixes::artist_scores(&plays, now);

    let mut likes = conn.prepare_cached(
        "SELECT a.id, a.name, COUNT(*) FROM tracks t
           JOIN track_artists ta ON ta.track_id = t.id AND ta.position = 0
           JOIN artists a ON a.id = ta.artist_id
          WHERE t.liked_at IS NOT NULL
          GROUP BY a.id",
    )?;
    let rows = likes.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (id, name, n) = row?;
        *score.entry(id.clone()).or_default() += (n as f64).min(LIKES_CAP) * LIKE_WEIGHT;
        names.entry(id).or_insert(name);
    }

    let mut follows =
        conn.prepare_cached("SELECT id, name FROM artists WHERE followed_at IS NOT NULL")?;
    let rows = follows.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (id, name) = row?;
        *score.entry(id.clone()).or_default() += FOLLOW_WEIGHT;
        names.entry(id).or_insert(name);
    }

    // Spotify's most played: the library's artist with that name, or the
    // name alone ("name:…", like artists known only by name elsewhere).
    let outside = external(conn)?;
    if !outside.artists.is_empty() {
        let mut by_name = conn.prepare_cached(
            "SELECT id, name FROM artists WHERE name = ?1 COLLATE NOCASE ORDER BY id LIMIT 1",
        )?;
        for (name, weight) in &outside.artists {
            let found = by_name
                .query_row([name], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .optional()?;
            let (id, shown) = found
                .unwrap_or_else(|| (format!("name:{}", name.to_lowercase()), name.clone()));
            *score.entry(id.clone()).or_default() += weight;
            names.entry(id).or_insert(shown);
        }
    }

    let mut out: Vec<ArtistTaste> = score
        .into_iter()
        .filter(|(_, s)| *s > 0.0)
        .filter_map(|(id, score)| {
            let name = names.get(&id)?.clone();
            Some(ArtistTaste { id, name, score })
        })
        .collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.id.cmp(&b.id)));
    Ok(out)
}

/// Artists among `ids` whose tags are missing or older than `max_age_s`.
pub fn tags_due(
    conn: &Connection,
    ids: &[String],
    now: i64,
    max_age_s: i64,
) -> Result<Vec<String>> {
    let mut stmt =
        conn.prepare_cached("SELECT fetched_at FROM artist_tags WHERE artist_id = ?1")?;
    let mut due = Vec::new();
    for id in ids {
        let at: Option<i64> = stmt.query_row([id], |r| r.get(0)).optional()?;
        if at.is_none_or(|t| now - t > max_age_s) {
            due.push(id.clone());
        }
    }
    Ok(due)
}

pub fn save_tags(
    conn: &Connection,
    id: &str,
    name: &str,
    tags: &[(String, u32)],
    now: i64,
) -> Result<()> {
    let json = serde_json::to_string(tags).unwrap_or_else(|_| "[]".into());
    conn.prepare_cached(
        "INSERT INTO artist_tags (artist_id, name, tags, fetched_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(artist_id) DO UPDATE SET name = excluded.name, tags = excluded.tags,
                                               fetched_at = excluded.fetched_at",
    )?
    .execute((id, name, json, now))?;
    Ok(())
}

/// Stored tags of every artist that has some.
pub fn all_tags(conn: &Connection) -> Result<HashMap<String, Vec<(String, u32)>>> {
    let mut stmt = conn.prepare_cached("SELECT artist_id, tags FROM artist_tags")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = HashMap::new();
    for row in rows {
        let (id, json) = row?;
        if let Ok(tags) = serde_json::from_str::<Vec<(String, u32)>>(&json)
            && !tags.is_empty()
        {
            out.insert(id, tags);
        }
    }
    Ok(out)
}

/// Canonical genres (stable ids) and the MusicBrainz tags that mean them.
/// Order matters: the first genre whose keyword a tag contains wins.
pub const GENRES: &[(&str, &[&str])] = &[
    (
        "reggaeton",
        &[
            "reggaeton",
            "reggaetón",
            "dembow",
            "urbano latino",
            "latin trap",
        ],
    ),
    ("kpop", &["k-pop", "kpop", "korean"]),
    (
        "jpop",
        &["j-pop", "jpop", "anime", "j-rock", "vocaloid", "japanese"],
    ),
    ("metal", &["metal", "deathcore"]),
    ("punk", &["punk", "emo", "hardcore"]),
    (
        "hiphop",
        &["hip hop", "hip-hop", "rap", "trap", "drill", "phonk"],
    ),
    ("rnb", &["r&b", "rnb", "soul", "funk"]),
    (
        "electronic",
        &[
            "electronic",
            "edm",
            "house",
            "techno",
            "trance",
            "dubstep",
            "drum and bass",
            "dnb",
            "electro",
            "hardstyle",
            "future bass",
            "synthwave",
            "idm",
        ],
    ),
    (
        "indie",
        &[
            "indie",
            "alternative",
            "shoegaze",
            "dream pop",
            "lo-fi",
            "lofi",
            "bedroom",
        ],
    ),
    ("rock", &["rock", "grunge"]),
    (
        "latin",
        &[
            "latin",
            "salsa",
            "bachata",
            "cumbia",
            "merengue",
            "vallenato",
            "regional mexican",
            "ranchera",
            "corrido",
            "bolero",
            "tango",
            "bossa nova",
            "mpb",
        ],
    ),
    ("jazz", &["jazz", "swing", "blues"]),
    (
        "classical",
        &[
            "classical",
            "orchestral",
            "soundtrack",
            "score",
            "piano",
            "opera",
            "baroque",
        ],
    ),
    ("country", &["country", "bluegrass", "americana"]),
    ("folk", &["folk", "singer-songwriter", "acoustic"]),
    ("reggae", &["reggae", "ska", "dub"]),
    ("christian", &["christian", "gospel", "worship"]),
    ("pop", &["pop", "dance"]),
];

/// The canonical genre a tag means, if any.
pub fn genre_of(tag: &str) -> Option<&'static str> {
    let tag = tag.to_lowercase();
    GENRES
        .iter()
        .find(|(_, words)| words.iter().any(|w| tag.contains(w)))
        .map(|(g, _)| *g)
}

fn votes(tags: &[(String, u32)]) -> HashMap<&'static str, u32> {
    let mut out: HashMap<&'static str, u32> = HashMap::new();
    for (tag, count) in tags {
        if let Some(g) = genre_of(tag) {
            *out.entry(g).or_default() += (*count).max(1);
        }
    }
    out
}

/// Genre weights (summing to 1) from artist affinity and their tags: each
/// artist spreads its score over its genres by tag votes.
pub fn genre_weights(
    artists: &[ArtistTaste],
    tags: &HashMap<String, Vec<(String, u32)>>,
) -> Vec<(&'static str, f64)> {
    let mut weights: HashMap<&'static str, f64> = HashMap::new();
    for a in artists {
        let Some(t) = tags.get(&a.id) else { continue };
        let v = votes(t);
        let total: f64 = v.values().map(|n| f64::from(*n)).sum();
        if total <= 0.0 {
            continue;
        }
        for (g, n) in v {
            *weights.entry(g).or_default() += a.score * f64::from(n) / total;
        }
    }
    let total: f64 = weights.values().sum();
    let mut out: Vec<(&'static str, f64)> = weights
        .into_iter()
        .map(|(g, w)| (g, if total > 0.0 { w / total } else { 0.0 }))
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    out
}

/// The genre with most tag votes for one artist.
pub fn main_genre(tags: &[(String, u32)]) -> Option<&'static str> {
    votes(tags)
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)))
        .map(|(g, _)| g)
}

/// The listener's artists whose main genre is `genre`, by affinity.
pub fn artists_of_genre<'a>(
    genre: &str,
    artists: &'a [ArtistTaste],
    tags: &HashMap<String, Vec<(String, u32)>>,
) -> Vec<&'a ArtistTaste> {
    artists
        .iter()
        .filter(|a| tags.get(&a.id).and_then(|t| main_genre(t)) == Some(genre))
        .collect()
}

/// The listener's own songs (liked or played) whose main artist is one of
/// `artists`, most played first.
pub fn known_tracks_by(
    conn: &Connection,
    artists: &[String],
    limit: usize,
) -> Result<Vec<sonora_common::Track>> {
    if artists.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; artists.len()].join(",");
    let sql = format!(
        "SELECT t.id FROM tracks t
           JOIN track_artists ta ON ta.track_id = t.id AND ta.position = 0
          WHERE ta.artist_id IN ({marks}) AND (t.liked_at IS NOT NULL OR t.play_count > 0)
            AND t.kind != 'local'
          ORDER BY t.play_count DESC, t.liked_at DESC LIMIT {limit}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let ids = stmt
        .query_map(rusqlite::params_from_iter(artists.iter()), |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    mixes::tracks_by_ids(conn, &ids)
}

/// Decades (e.g. 2010) of the listener's songs with at least `min` songs,
/// most songs first.
pub fn decades(conn: &Connection, min: usize) -> Result<Vec<(i64, usize)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT (year / 10) * 10 AS d, COUNT(*) FROM tracks
          WHERE year BETWEEN 1950 AND 2100 AND (liked_at IS NOT NULL OR play_count > 0)
            AND kind != 'local'
          GROUP BY d ORDER BY COUNT(*) DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? as usize))
    })?;
    Ok(rows
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter(|(_, n)| *n >= min)
        .collect())
}

/// The listener's songs of one decade, most played first.
pub fn decade_tracks(
    conn: &Connection,
    decade: i64,
    limit: usize,
) -> Result<Vec<sonora_common::Track>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id FROM tracks
          WHERE year BETWEEN ?1 AND ?1 + 9 AND (liked_at IS NOT NULL OR play_count > 0)
            AND kind != 'local'
          ORDER BY play_count DESC, liked_at DESC LIMIT ?2",
    )?;
    let ids = stmt
        .query_map((decade, limit as i64), |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    mixes::tracks_by_ids(conn, &ids)
}

/// Random liked songs (the DJ's "my favorites").
pub fn favorite_tracks(conn: &Connection, limit: usize) -> Result<Vec<sonora_common::Track>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id FROM tracks WHERE liked_at IS NOT NULL AND kind != 'local'
          ORDER BY random() LIMIT ?1",
    )?;
    let ids = stmt
        .query_map([limit as i64], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    mixes::tracks_by_ids(conn, &ids)
}

/// Most played songs between `from` and `to` (unix seconds), most first.
pub fn played_between(
    conn: &Connection,
    from: i64,
    to: i64,
    limit: usize,
) -> Result<Vec<sonora_common::Track>> {
    let mut stmt = conn.prepare_cached(
        "SELECT track_id FROM plays WHERE played_at BETWEEN ?1 AND ?2 AND skipped = 0
          GROUP BY track_id ORDER BY COUNT(*) DESC, max(played_at) DESC LIMIT ?3",
    )?;
    let ids = stmt
        .query_map((from, to, limit as i64), |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    mixes::tracks_by_ids(conn, &ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(id: &str, score: f64) -> ArtistTaste {
        ArtistTaste {
            id: id.into(),
            name: id.into(),
            score,
        }
    }

    fn tags(list: &[(&str, u32)]) -> Vec<(String, u32)> {
        list.iter().map(|(t, c)| ((*t).to_owned(), *c)).collect()
    }

    #[test]
    fn tags_map_to_canonical_genres() {
        assert_eq!(genre_of("Reggaeton"), Some("reggaeton"));
        assert_eq!(genre_of("progressive metal"), Some("metal"));
        assert_eq!(genre_of("alternative rock"), Some("indie"));
        assert_eq!(genre_of("hip hop"), Some("hiphop"));
        assert_eq!(genre_of("synthpop"), Some("pop"));
        assert_eq!(genre_of("british"), None);
    }

    #[test]
    fn weights_follow_affinity_and_votes() {
        let artists = vec![a("rocker", 3.0), a("raver", 1.0), a("unknown", 5.0)];
        let mut t = HashMap::new();
        t.insert("rocker".to_owned(), tags(&[("rock", 4), ("hard rock", 2)]));
        t.insert("raver".to_owned(), tags(&[("house", 1), ("techno", 1)]));
        let w = genre_weights(&artists, &t);
        assert_eq!(w[0].0, "rock");
        assert!((w[0].1 - 0.75).abs() < 1e-9);
        assert_eq!(w[1], ("electronic", 0.25));
        // Someone who never listens to reggaeton gets no reggaeton.
        assert!(w.iter().all(|(g, _)| *g != "reggaeton"));
        assert_eq!(main_genre(&t["rocker"]), Some("rock"));
        assert_eq!(artists_of_genre("rock", &artists, &t).len(), 1);
    }

    #[test]
    fn affinity_counts_follows_and_tags_are_stored() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            c.execute(
                "INSERT INTO artists (id, name, followed_at, updated_at) VALUES ('ar1', 'Uno', 1, 1)",
                [],
            )?;
            let got = artist_affinity(c, 1_000_000)?;
            assert_eq!(got.len(), 1);
            assert_eq!(got[0].name, "Uno");
            assert!((got[0].score - FOLLOW_WEIGHT).abs() < 1e-9);
            save_tags(c, "ar1", "Uno", &tags(&[("rock", 2)]), 10)?;
            let due = tags_due(c, &["ar1".into(), "ar2".into()], 20, 100)?;
            assert_eq!(due, vec!["ar2".to_owned()]);
            assert_eq!(all_tags(c)?["ar1"][0].0, "rock");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn spotify_top_artists_add_to_the_taste() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::Database::open(&dir.path().join("sonora.db")).unwrap();
        db.write_blocking(|c| {
            c.execute(
                "INSERT INTO artists (id, name, updated_at) VALUES ('ar1', 'Uno', 1)",
                [],
            )?;
            save_external(
                c,
                &ExternalTaste {
                    fetched_at: 5,
                    artists: vec![("UNO".into(), 4.0), ("Nuevo".into(), 2.0)],
                },
            )?;
            assert_eq!(external(c)?.fetched_at, 5);
            let got = artist_affinity(c, 1_000_000)?;
            assert_eq!(got[0].id, "ar1");
            assert!((got[0].score - 4.0).abs() < 1e-9);
            assert_eq!(got[1].id, "name:nuevo");
            assert_eq!(got[1].name, "Nuevo");
            Ok(())
        })
        .unwrap();
    }
}
