//! Smarter search (T5.42). YouTube Music misses songs a listener expects:
//! "me matas" (or even "me mata") never brings Morat's "Me Mata", only
//! "me mata morat" does. Next to the plain search, Sonora tries the query's
//! singular/plural, searches "query + artist" for the artists the results
//! point at (an artist card under a song title means they have a known song
//! called like that), and returns the songs whose title matches, the ones by
//! artists the listener plays first.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use sonora_common::{ShelfItem, Track, TrackKind};
use sonora_sync::matcher::{fold, normalize_title};
use sonora_ytm::{SearchFilter, SearchPage, Ytm};
use specta::Type;

/// What the smart search adds to the plain one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Type)]
pub struct SearchBoost {
    /// A better top result: a song by an artist the listener plays whose
    /// title matches, when the plain top isn't one.
    pub top: Option<Track>,
    /// Songs to show first, best first.
    pub songs: Vec<Track>,
}

/// Artists searched together with the query, at most.
const HINTED_ARTISTS: usize = 2;
/// Songs returned, at most.
const MAX_SONGS: usize = 5;
/// A title this close to what was typed counts as the song asked for: the
/// same words (in either number), or a typo away. "Te Mata" or "Me Mata Mi
/// Maye" are other songs, not "me matas".
const TITLE_MATCH: f64 = 0.96;

/// The query with its last word's number flipped: "me matas" ↔ "me mata".
pub fn number_variant(query: &str) -> Option<String> {
    let q = query.trim();
    let (head, last) = match q.rsplit_once(' ') {
        Some((h, l)) => (Some(h), l),
        None => (None, q),
    };
    if last.chars().count() < 3 || !last.chars().all(char::is_alphabetic) {
        return None;
    }
    let flipped = match last.strip_suffix(['s', 'S']) {
        Some(stem) => stem.to_owned(),
        None => format!("{last}s"),
    };
    Some(match head {
        Some(h) => format!("{h} {flipped}"),
        None => flipped,
    })
}

/// How well a title matches what was typed (0–1): its main title, without
/// "(con …)" or " - Remix", folded, against each wording. Plain
/// Jaro-Winkler: one title containing the other is no bonus here.
fn title_match(title: &str, wordings: &[String]) -> f64 {
    let t = normalize_title(title).title;
    wordings
        .iter()
        .map(|w| {
            if t == *w {
                1.0
            } else {
                strsim::jaro_winkler(&t, w)
            }
        })
        .fold(0.0, f64::max)
}

/// The listener's affinity (0–1) for the most liked artist of a track.
fn known_score(t: &Track, known: &HashMap<String, f64>) -> f64 {
    t.artists
        .iter()
        .filter_map(|a| known.get(&fold(&a.name)))
        .copied()
        .fold(0.0, f64::max)
}

fn tracks_of(page: &SearchPage) -> impl Iterator<Item = &Track> {
    page.top.iter().chain(&page.items).filter_map(|i| match i {
        ShelfItem::Track(t) => Some(t),
        _ => None,
    })
}

/// Picks what to add from the pages already fetched. `pages` are the plain
/// search first, then the variant's; `by_artist` the "query + artist" ones.
pub fn rank(
    query: &str,
    pages: &[Option<SearchPage>],
    hinted: &[String],
    by_artist: &[SearchPage],
    known: &HashMap<String, f64>,
) -> SearchBoost {
    let mut wordings = vec![fold(query)];
    if let Some(v) = number_variant(query) {
        wordings.push(fold(&v));
    }
    let hinted: HashSet<&str> = hinted.iter().map(String::as_str).collect();
    let mut scored: Vec<(f64, f64, &Track)> = Vec::new();
    for t in pages
        .iter()
        .flatten()
        .flat_map(tracks_of)
        .chain(by_artist.iter().flat_map(tracks_of))
    {
        let tm = title_match(&t.title, &wordings);
        if tm < TITLE_MATCH {
            continue;
        }
        let k = known_score(t, known);
        let hint = t
            .artists
            .iter()
            .any(|a| hinted.contains(fold(&a.name).as_str()));
        // Songs YouTube Music already ranks keep their place unless the
        // listener knows the artist or the results pointed at them.
        if k == 0.0 && !hint {
            continue;
        }
        let song = if t.kind == TrackKind::Song { 0.05 } else { 0.0 };
        let score = tm + 0.6 * k + if hint { 0.25 } else { 0.0 } + song;
        scored.push((score, k, t));
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut seen_ids = HashSet::new();
    let mut seen_songs = HashSet::new();
    let mut songs: Vec<(f64, Track)> = Vec::new();
    for (_, k, t) in scored {
        let artist = t.artists.first().map(|a| fold(&a.name)).unwrap_or_default();
        let key = (normalize_title(&t.title).title, artist);
        if seen_ids.insert(t.video_id.clone()) && seen_songs.insert(key) {
            songs.push((k, t.clone()));
        }
        if songs.len() == MAX_SONGS {
            break;
        }
    }

    // A better top result only for an artist the listener plays, and only
    // when the plain top isn't already what they meant.
    let plain_top = pages
        .first()
        .and_then(|p| p.as_ref())
        .and_then(|p| p.top.as_ref());
    let keep_top = match plain_top {
        Some(ShelfItem::Track(t)) => {
            title_match(&t.title, &wordings) >= TITLE_MATCH && known_score(t, known) > 0.0
        }
        // The query is an artist, album or playlist name.
        Some(ShelfItem::Artist(a)) => wordings.contains(&fold(&a.name)),
        Some(ShelfItem::Album(a)) => wordings.contains(&fold(&a.title)),
        Some(ShelfItem::Playlist(p)) => wordings.contains(&fold(&p.title)),
        _ => false,
    };
    let top = songs
        .first()
        .filter(|(k, t)| *k > 0.0 && !keep_top && Some(&t.video_id) != top_id(plain_top))
        .map(|(_, t)| t.clone());
    SearchBoost {
        top,
        songs: songs.into_iter().map(|(_, t)| t).collect(),
    }
}

fn top_id(top: Option<&ShelfItem>) -> Option<&String> {
    match top {
        Some(ShelfItem::Track(t)) => Some(&t.video_id),
        _ => None,
    }
}

/// An artist the results point at.
#[derive(Debug, Clone, PartialEq)]
struct Hint {
    /// Folded name (compared with the songs' artists).
    key: String,
    name: String,
    /// Which wording's results showed the card (completed with the name).
    wording: usize,
}

/// Artists the results point at (artist cards), the ones the listener plays
/// first; never one already named in the query.
fn hinted_artists(
    query: &str,
    pages: &[Option<SearchPage>],
    known: &HashMap<String, f64>,
) -> Vec<Hint> {
    let q = fold(query);
    let mut seen = HashSet::new();
    let mut out: Vec<Hint> = Vec::new();
    for (wording, page) in pages.iter().enumerate() {
        let Some(page) = page else { continue };
        for item in page.top.iter().chain(&page.items) {
            if let ShelfItem::Artist(a) = item {
                let key = fold(&a.name);
                if key.is_empty() || q.contains(&key) {
                    continue;
                }
                if seen.insert(key.clone()) {
                    out.push(Hint {
                        key,
                        name: a.name.clone(),
                        wording,
                    });
                }
            }
        }
    }
    // Stable: the listener's artists first, then the results' order.
    out.sort_by(|a, b| {
        let ka = known.get(&a.key).copied().unwrap_or(0.0);
        let kb = known.get(&b.key).copied().unwrap_or(0.0);
        kb.total_cmp(&ka)
    });
    out.truncate(HINTED_ARTISTS);
    out
}

/// The smart search: the plain query (cached: the view just ran it), its
/// singular/plural, then "query + artist" for the hinted artists.
pub async fn boost(ytm: &Ytm, query: &str, known: &HashMap<String, f64>) -> SearchBoost {
    let q = query.trim();
    let mut wordings = vec![q.to_owned()];
    if let Some(v) = number_variant(q) {
        wordings.push(v);
    }
    let pages: Vec<Option<SearchPage>> =
        futures_util::future::join_all(wordings.iter().map(|w| ytm.search(w, None, None)))
            .await
            .into_iter()
            .map(Result::ok)
            .collect();
    let hinted = hinted_artists(q, &pages, known);
    let queries: Vec<String> = hinted
        .iter()
        .map(|h| format!("{} {}", wordings[h.wording], h.name))
        .collect();
    let by_artist: Vec<SearchPage> = futures_util::future::join_all(
        queries
            .iter()
            .map(|text| ytm.search(text, Some(SearchFilter::Songs), None)),
    )
    .await
    .into_iter()
    .filter_map(Result::ok)
    .collect();
    let keys: Vec<String> = hinted.into_iter().map(|h| h.key).collect();
    rank(q, &pages, &keys, &by_artist, known)
}

#[cfg(test)]
mod tests {
    use sonora_common::{ArtistRef, ArtistSummary};

    use super::*;

    fn song(id: &str, title: &str, artist: &str) -> ShelfItem {
        ShelfItem::Track(Track {
            video_id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef {
                id: None,
                name: artist.into(),
            }],
            album: None,
            duration_ms: None,
            thumbnail: None,
            explicit: false,
            kind: TrackKind::Song,
            year: None,
        })
    }

    fn artist(name: &str) -> ShelfItem {
        ShelfItem::Artist(ArtistSummary {
            id: format!("id-{name}"),
            name: name.into(),
            thumbnail: None,
            subscribers: None,
        })
    }

    #[test]
    fn number_variant_flips_the_last_word() {
        assert_eq!(number_variant("me matas").as_deref(), Some("me mata"));
        assert_eq!(number_variant("me mata").as_deref(), Some("me matas"));
        assert_eq!(number_variant("Despacito").as_deref(), Some("Despacitos"));
        assert_eq!(number_variant("me 22"), None);
        assert_eq!(number_variant("yo"), None);
    }

    /// What YouTube Music really returns (2026-10-11): "me matas" has no
    /// Morat; "me mata" shows Morat's artist card; "me mata Morat" has it.
    fn me_matas() -> (Vec<Option<SearchPage>>, Vec<SearchPage>) {
        let plain = SearchPage {
            top: Some(song("rk", "Me Matas", "Rakim & Ken-y")),
            items: vec![
                song(
                    "bb",
                    "Me Mata (con Arcangel, Almighty y Noriel)",
                    "Bad Bunny",
                ),
                song("ea", "Me Matas", "Eslabon Armado"),
            ],
            continuation: None,
        };
        let variant = SearchPage {
            top: Some(song(
                "bb",
                "Me Mata (con Arcangel, Almighty y Noriel)",
                "Bad Bunny",
            )),
            items: vec![song("fq", "Me Mata", "Frank Quintero"), artist("Morat")],
            continuation: None,
        };
        let by_artist = SearchPage {
            top: None,
            items: vec![
                song("mo", "Me Mata", "Morat"),
                song("ec", "Eclipse Solar", "Morat"),
                song("ma", "Me Mata", "Mora"),
            ],
            continuation: None,
        };
        (vec![Some(plain), Some(variant)], vec![by_artist])
    }

    #[test]
    fn a_listener_of_morat_gets_me_mata_on_top() {
        let (pages, by_artist) = me_matas();
        let known = HashMap::from([("morat".to_owned(), 1.0)]);
        let hints = hinted_artists("me matas", &pages, &known);
        assert_eq!((hints[0].name.as_str(), hints[0].wording), ("Morat", 1));
        let b = rank("me matas", &pages, &["morat".into()], &by_artist, &known);
        assert_eq!(b.top.as_ref().map(|t| t.video_id.as_str()), Some("mo"));
        assert_eq!(b.songs[0].video_id, "mo");
        // Not the other Morat song, nor "Mora".
        assert!(
            b.songs
                .iter()
                .all(|t| t.video_id != "ec" && t.video_id != "ma")
        );
    }

    #[test]
    fn other_songs_with_similar_titles_stay_out() {
        let known = HashMap::from([("feid".to_owned(), 1.0), ("diomedes diaz".to_owned(), 1.0)]);
        let page = SearchPage {
            top: None,
            items: vec![
                song("te", "TE MATA", "Feid"),
                song("dd", "Me Mata Mi Maye", "Diomedes Díaz"),
                song("ty", "Me Matass", "Feid"),
            ],
            continuation: None,
        };
        let b = rank("me matas", &[Some(page)], &[], &[], &known);
        let ids: Vec<&str> = b.songs.iter().map(|t| t.video_id.as_str()).collect();
        assert_eq!(ids, ["ty"]);
    }

    #[test]
    fn without_knowing_the_artist_the_song_still_comes_first_but_not_on_top() {
        let (pages, by_artist) = me_matas();
        let b = rank(
            "me matas",
            &pages,
            &["morat".into()],
            &by_artist,
            &HashMap::new(),
        );
        assert_eq!(b.top, None);
        assert_eq!(b.songs.first().map(|t| t.video_id.as_str()), Some("mo"));
    }

    #[test]
    fn a_known_artist_already_on_top_stays() {
        let (pages, by_artist) = me_matas();
        let known = HashMap::from([("rakim ken y".to_owned(), 1.0), ("morat".to_owned(), 0.5)]);
        let b = rank("me matas", &pages, &["morat".into()], &by_artist, &known);
        assert_eq!(b.top, None);
    }

    #[test]
    fn an_artist_named_in_the_query_is_not_searched_again() {
        let (pages, _) = me_matas();
        assert!(hinted_artists("me mata morat", &pages, &HashMap::new()).is_empty());
    }
}
