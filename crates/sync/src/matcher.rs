//! Song matching (docs/specs/sync.md, "Emparejado de canciones"): text
//! normalization, variant detection and a 0–1 score between two tracks.
//! Used to find the "song" version of a music video (F2) and, later, to
//! match tracks across services (F3).

use sonora_common::{Track, TrackKind};
use strsim::jaro_winkler;

use crate::provider::{RemoteKind, RemoteTrack, TrackQuery};
use unicode_normalization::UnicodeNormalization;

/// Automatic match threshold.
pub const AUTO_MATCH: f64 = 0.90;
/// Below this, "not found"; in between, the user reviews.
pub const REVIEW: f64 = 0.70;

/// Words in brackets or after dashes that don't change the song.
const NOISE: [&str; 17] = [
    "official music video",
    "official video",
    "official audio",
    "official lyric video",
    "lyric video",
    "lyrics video",
    "lyrics",
    "lyric",
    "audio",
    "visualizer",
    "video oficial",
    "audio oficial",
    "letra",
    "hd",
    "hq",
    "4k",
    "mv",
];

/// Variants that make a different recording.
const VARIANTS: [(&str, Variant); 14] = [
    ("live", Variant::Live),
    ("en vivo", Variant::Live),
    ("acoustic", Variant::Acoustic),
    ("acustico", Variant::Acoustic),
    ("remix", Variant::Remix),
    ("instrumental", Variant::Instrumental),
    ("sped up", Variant::SpedUp),
    ("speed up", Variant::SpedUp),
    ("slowed", Variant::Slowed),
    ("cover", Variant::Cover),
    ("karaoke", Variant::Karaoke),
    ("version", Variant::Version),
    ("demo", Variant::Version),
    ("extended", Variant::Version),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Variant {
    Live,
    Acoustic,
    Remix,
    Instrumental,
    SpedUp,
    Slowed,
    Cover,
    Karaoke,
    Version,
}

/// A title reduced to what identifies the song.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormTitle {
    pub title: String,
    /// Artists named with feat./ft./with/con.
    pub featured: Vec<String>,
    pub variants: Vec<Variant>,
}

/// Lowercase, NFKD without combining marks, punctuation to spaces, spaces collapsed.
pub fn fold(text: &str) -> String {
    let lowered: String = text
        .nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase();
    let spaced: String = lowered
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn has_word(haystack: &str, phrase: &str) -> bool {
    haystack == phrase
        || haystack.starts_with(&format!("{phrase} "))
        || haystack.ends_with(&format!(" {phrase}"))
        || haystack.contains(&format!(" {phrase} "))
}

/// Splits "Song (feat. X) [Official Video] - Remastered 2011" into its parts.
pub fn normalize_title(raw: &str) -> NormTitle {
    // Collect bracketed and dash-separated segments apart from the main title.
    let mut main = String::new();
    let mut extras: Vec<String> = Vec::new();
    let mut depth = 0usize;
    let mut current = String::new();
    for c in raw.chars() {
        match c {
            '(' | '[' | '{' => {
                if depth == 0 {
                    main.push_str(&current);
                    current.clear();
                } else {
                    current.push(c);
                }
                depth += 1;
            }
            ')' | ']' | '}' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    extras.push(std::mem::take(&mut current));
                } else {
                    current.push(c);
                }
            }
            _ => current.push(c),
        }
    }
    if depth == 0 {
        main.push_str(&current);
    } else {
        extras.push(current);
    }
    // " - Remastered 2011", " – Live": trailing dash segments are extras too.
    let mut parts = main.split(" - ").flat_map(|p| p.split(" – "));
    let title_part = parts.next().unwrap_or_default().to_owned();
    extras.extend(parts.map(str::to_owned));

    let mut featured = Vec::new();
    let mut variants = Vec::new();
    // "feat. X" inside the main title: split the artists on the raw text
    // (folding would drop the "&" separators).
    let mut title_raw = title_part.as_str();
    let lower = title_raw.to_lowercase();
    for marker in [" feat. ", " feat ", " ft. ", " ft ", " featuring "] {
        if let Some(i) = lower.find(marker)
            && title_raw.is_char_boundary(i)
            && title_raw.is_char_boundary(i + marker.len())
        {
            featured.extend(split_artists(&title_raw[i + marker.len()..]));
            title_raw = &title_raw[..i];
            break;
        }
    }
    let mut title = fold(title_raw);
    for extra in extras {
        let raw = extra.trim();
        let raw_lower = raw.to_lowercase();
        if let Some(m) = [
            "feat. ",
            "feat ",
            "ft. ",
            "ft ",
            "featuring ",
            "with ",
            "con ",
        ]
        .iter()
        .find(|m| raw_lower.starts_with(**m))
            && raw.is_char_boundary(m.len())
        {
            featured.extend(split_artists(&raw[m.len()..]));
            continue;
        }
        let e = fold(raw);
        if e.is_empty() {
            continue;
        }
        let mut found = false;
        for (word, v) in VARIANTS {
            if has_word(&e, word) && !variants.contains(&v) {
                variants.push(v);
                found = true;
            }
        }
        // Remasters are the same recording; noise words are just labels.
        if found || e.starts_with("remaster") || NOISE.iter().any(|n| has_word(&e, n)) {
            continue;
        }
        // Anything else in brackets stays part of the title ("Part 2").
        title = format!("{title} {e}");
    }
    variants.sort();
    NormTitle {
        title,
        featured,
        variants,
    }
}

fn split_artists(text: &str) -> Vec<String> {
    text.split(&[',', '&'][..])
        .flat_map(|p| p.split(" and ").flat_map(|q| q.split(" y ")))
        .map(fold)
        .filter(|a| !a.is_empty())
        .collect()
}

/// Video titles often read "Artist - Song": drop the artist part when it
/// matches one of the track's artists.
pub fn strip_artist_prefix<'a>(title: &'a str, artists: &[String]) -> &'a str {
    for sep in [" - ", " – ", " — "] {
        if let Some((head, tail)) = title.split_once(sep) {
            let head = fold(head);
            if artists.iter().any(|a| sim(&fold(a), &head) >= 0.9) {
                return tail.trim();
            }
        }
    }
    title
}

/// Jaro-Winkler with a bonus when one text contains the other completely.
pub fn sim(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let base = jaro_winkler(a, b);
    if a != b && (a.contains(b) || b.contains(a)) {
        (base + 0.1).clamp(0.9, 1.0)
    } else {
        base
    }
}

/// What the matcher compares: a track from either side.
#[derive(Debug, Clone, PartialEq)]
pub struct Song {
    pub title: String,
    pub artists: Vec<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    /// A video (music video or upload) rather than the studio recording.
    pub is_video: bool,
}

impl From<&Track> for Song {
    fn from(t: &Track) -> Self {
        Self {
            title: t.title.clone(),
            artists: t.artists.iter().map(|a| a.name.clone()).collect(),
            album: t.album.as_ref().map(|a| a.title.clone()),
            duration_ms: t.duration_ms,
            is_video: t.kind == TrackKind::Video,
        }
    }
}

impl From<&RemoteTrack> for Song {
    fn from(t: &RemoteTrack) -> Self {
        Self {
            title: t.title.clone(),
            artists: t.artists.clone(),
            album: t.album.clone(),
            duration_ms: t.duration_ms,
            is_video: t.kind == RemoteKind::Video,
        }
    }
}

/// Share of words the two titles have in common (a word counts when it is
/// almost the same, so small spelling differences still pair).
fn word_overlap(a: &str, b: &str) -> f64 {
    let (wa, wb): (Vec<&str>, Vec<&str>) = (a.split(' ').collect(), b.split(' ').collect());
    let paired = wa
        .iter()
        .filter(|x| wb.iter().any(|y| jaro_winkler(x, y) >= 0.92))
        .count();
    paired as f64 / wa.len().max(wb.len()) as f64
}

/// Title similarity: Jaro-Winkler alone rewards a shared beginning too much
/// ("99 Luftballons" vs "99 Red Balloons"), so it is averaged with the words
/// in common. Identical or contained titles keep `sim`'s full score.
fn title_sim(a: &str, b: &str) -> f64 {
    let base = sim(a, b);
    if a == b || a.contains(b) || b.contains(a) {
        return base;
    }
    (base + word_overlap(a, b)) / 2.0
}

/// Artist names of a song (main + featured), folded.
fn artist_set(song: &Song, norm: &NormTitle) -> Vec<String> {
    let mut out: Vec<String> = song.artists.iter().flat_map(|a| split_artists(a)).collect();
    out.extend(norm.featured.iter().cloned());
    // YouTube channels often add " - Topic" or "VEVO".
    for a in &mut out {
        for suffix in [" topic", "vevo", " official"] {
            if let Some(s) = a.strip_suffix(suffix) {
                *a = s.trim().to_owned();
            }
        }
    }
    out.retain(|a| !a.is_empty());
    out.dedup();
    out
}

/// Best pairing between two artist sets: average over the smaller set.
fn artists_sim(a: &[String], b: &[String]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let (small, large) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let total: f64 = small
        .iter()
        .map(|x| large.iter().map(|y| sim(x, y)).fold(0.0, f64::max))
        .sum();
    total / small.len() as f64
}

fn duration_score(a: Option<u64>, b: Option<u64>) -> Option<f64> {
    let (a, b) = (a?, b?);
    let delta = (a as f64 - b as f64).abs() / 1000.0;
    Some(if delta <= 2.0 {
        1.0
    } else if delta >= 10.0 {
        0.0
    } else {
        1.0 - (delta - 2.0) / 8.0
    })
}

/// Score 0–1 that `candidate` is the same song as `source`.
pub fn score(source: &Track, candidate: &Track) -> f64 {
    score_songs(&Song::from(source), &Song::from(candidate))
}

/// Score 0–1 between two songs from any side.
pub fn score_songs(source: &Song, candidate: &Song) -> f64 {
    // Video titles often start with "Artist - ".
    let source_title = strip_artist_prefix(&source.title, &source.artists);
    let candidate_title = strip_artist_prefix(&candidate.title, &candidate.artists);
    let (ns, nc) = (
        normalize_title(source_title),
        normalize_title(candidate_title),
    );
    let title = title_sim(&ns.title, &nc.title);
    let artists = artists_sim(&artist_set(source, &ns), &artist_set(candidate, &nc));
    let duration = duration_score(source.duration_ms, candidate.duration_ms);
    let album = match (&source.album, &candidate.album) {
        (Some(a), Some(b)) => Some(sim(&normalize_title(a).title, &normalize_title(b).title)),
        _ => None,
    };
    // Weights 0.45/0.30/0.15/0.10; missing parts give their weight to the rest.
    let mut parts = vec![(0.45, title), (0.30, artists)];
    if let Some(d) = duration {
        parts.push((0.15, d));
    }
    if let Some(a) = album {
        parts.push((0.10, a));
    }
    let weight: f64 = parts.iter().map(|(w, _)| w).sum();
    let mut s = parts.iter().map(|(w, v)| w * v).sum::<f64>() / weight;
    if ns.variants != nc.variants {
        s -= 0.35;
    }
    s.clamp(0.0, 1.0)
}

/// A candidate's position in the list it came from, and its score.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ranked {
    pub index: usize,
    pub score: f64,
}

/// Penalty for a video when a studio recording scores about as well.
const VIDEO_PENALTY: f64 = 0.05;

/// Scores every candidate, best first. A video loses a little when there
/// is a song candidate within the same margin, so the recording wins.
pub fn rank(source: &Song, candidates: &[Song]) -> Vec<Ranked> {
    let raw: Vec<f64> = candidates.iter().map(|c| score_songs(source, c)).collect();
    let best_song = candidates
        .iter()
        .zip(&raw)
        .filter(|(c, _)| !c.is_video)
        .map(|(_, s)| *s)
        .fold(f64::NEG_INFINITY, f64::max);
    let mut ranked: Vec<Ranked> = candidates
        .iter()
        .zip(raw)
        .enumerate()
        .map(|(index, (c, s))| {
            let score = if c.is_video && best_song >= s - VIDEO_PENALTY {
                (s - VIDEO_PENALTY).max(0.0)
            } else {
                s
            };
            Ranked { index, score }
        })
        .collect();
    ranked.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.index.cmp(&b.index)));
    ranked
}

/// What to do with a source track once its candidates are ranked.
#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    /// ≥ 0.90: take it.
    Auto(Ranked),
    /// 0.70–0.90: ask the user, with the best three.
    Review(Vec<Ranked>),
    /// < 0.70: not found (the best three are kept for a manual pick).
    NotFound(Vec<Ranked>),
}

/// Applies the thresholds to a ranking (best first).
pub fn decide(ranked: &[Ranked]) -> Decision {
    let top: Vec<Ranked> = ranked.iter().take(3).copied().collect();
    match ranked.first() {
        Some(best) if best.score >= AUTO_MATCH => Decision::Auto(*best),
        Some(best) if best.score >= REVIEW => Decision::Review(top),
        _ => Decision::NotFound(top),
    }
}

/// The query for a song: its main artist and title, without the labels.
pub fn query_for(song: &Song, isrc: Option<&str>) -> TrackQuery {
    TrackQuery {
        title: strip_artist_prefix(&song.title, &song.artists).to_owned(),
        artists: song.artists.clone(),
        album: song.album.clone(),
        duration_ms: song.duration_ms,
        isrc: isrc.map(str::to_owned),
    }
}

/// Search text: "{main artist} {normalized title}", keeping the words that
/// make a different recording (so a live source finds live candidates).
pub fn search_text(query: &TrackQuery) -> String {
    let norm = normalize_title(&query.title);
    let mut words = Vec::new();
    if let Some(main) = query.artists.first() {
        words.push(fold(main));
    }
    words.push(norm.title.clone());
    for v in &norm.variants {
        words.push(variant_word(*v).to_owned());
    }
    words.retain(|w| !w.is_empty());
    words.join(" ")
}

fn variant_word(v: Variant) -> &'static str {
    match v {
        Variant::Live => "live",
        Variant::Acoustic => "acoustic",
        Variant::Remix => "remix",
        Variant::Instrumental => "instrumental",
        Variant::SpedUp => "sped up",
        Variant::Slowed => "slowed",
        Variant::Cover => "cover",
        Variant::Karaoke => "karaoke",
        Variant::Version => "version",
    }
}

/// Best candidate and its score, if any reaches `threshold`.
pub fn best_match<'a>(
    source: &Track,
    candidates: &'a [Track],
    threshold: f64,
) -> Option<(&'a Track, f64)> {
    candidates
        .iter()
        .map(|c| (c, score(source, c)))
        .filter(|(_, s)| *s >= threshold)
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// Duplicates "probably the same song" (docs/specs/playlists-export.md):
/// same normalized title (and variants) and main artist, durations within
/// ±3 s. Tracks are `(key, track)`; returns groups of ≥ 2 keys, in input
/// order. Identical track ids are left to the exact-duplicate check.
pub fn probable_duplicates<K: Clone>(tracks: &[(K, &Track)]) -> Vec<Vec<K>> {
    const TOLERANCE_MS: u64 = 3_000;
    let key = |t: &Track| {
        let n = normalize_title(&t.title);
        let artist = t.artists.first().map(|a| fold(&a.name)).unwrap_or_default();
        (n.title, n.variants, artist)
    };
    let keys: Vec<_> = tracks.iter().map(|(_, t)| key(t)).collect();
    let mut used = vec![false; tracks.len()];
    let mut groups = Vec::new();
    for i in 0..tracks.len() {
        if used[i] || keys[i].0.is_empty() {
            continue;
        }
        let mut group = vec![i];
        for j in i + 1..tracks.len() {
            let (a, b) = (tracks[i].1, tracks[j].1);
            let close = match (a.duration_ms, b.duration_ms) {
                (Some(x), Some(y)) => x.abs_diff(y) <= TOLERANCE_MS,
                _ => true,
            };
            if !used[j] && keys[j] == keys[i] && close && a.video_id != b.video_id {
                group.push(j);
            }
        }
        if group.len() > 1 {
            for &g in &group {
                used[g] = true;
            }
            groups.push(group.into_iter().map(|g| tracks[g].0.clone()).collect());
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use sonora_common::{AlbumRef, ArtistRef, TrackKind};

    use super::*;

    fn t(title: &str, artist: &str, ms: Option<u64>, kind: TrackKind) -> Track {
        Track {
            video_id: "x".into(),
            title: title.into(),
            artists: artist
                .split(", ")
                .map(|a| ArtistRef {
                    id: None,
                    name: a.into(),
                })
                .collect(),
            album: None,
            duration_ms: ms,
            thumbnail: None,
            explicit: false,
            kind,
            year: None,
        }
    }

    #[test]
    fn normalization_strips_labels_and_keeps_variants() {
        let n = normalize_title("Instant Crush (Official Video) ft. Julian Casablancas");
        assert_eq!(n.title, "instant crush");
        assert_eq!(n.featured, ["julian casablancas"]);
        assert!(n.variants.is_empty());

        let n = normalize_title("Canción Número 1 [En Vivo] - Remastered 2011");
        assert_eq!(n.title, "cancion numero 1");
        assert_eq!(n.variants, [Variant::Live]);

        let n = normalize_title("One More Time (Radio Edit)");
        assert_eq!(n.title, "one more time radio edit");

        let n = normalize_title("Tití Me Preguntó (feat. Nadie & Otro)");
        assert_eq!(n.title, "titi me pregunto");
        assert_eq!(n.featured, ["nadie", "otro"]);
    }

    #[test]
    fn music_video_matches_its_song_version() {
        let video = t(
            "Daft Punk - Instant Crush (Official Video) ft. Julian Casablancas",
            "Daft Punk",
            Some(340_000),
            TrackKind::Video,
        );
        // The artist is in the title of many videos: remove it like channels do.
        let video = Track {
            title: "Instant Crush (Official Video) ft. Julian Casablancas".into(),
            ..video
        };
        let song = t(
            "Instant Crush (feat. Julian Casablancas)",
            "Daft Punk, Julian Casablancas",
            Some(338_000),
            TrackKind::Song,
        );
        let s = score(&video, &song);
        assert!(s >= AUTO_MATCH, "{s}");
    }

    #[test]
    fn different_recordings_and_songs_do_not_match() {
        let studio = t("Hotel California", "Eagles", Some(391_000), TrackKind::Song);
        let live = t(
            "Hotel California (Live)",
            "Eagles",
            Some(430_000),
            TrackKind::Song,
        );
        assert!(score(&studio, &live) < REVIEW, "{}", score(&studio, &live));
        let other = t("Take It Easy", "Eagles", Some(211_000), TrackKind::Song);
        assert!(
            score(&studio, &other) < REVIEW,
            "{}",
            score(&studio, &other)
        );
        let cover = t(
            "Hotel California",
            "Gipsy Kings",
            Some(350_000),
            TrackKind::Song,
        );
        assert!(
            score(&studio, &cover) < AUTO_MATCH,
            "{}",
            score(&studio, &cover)
        );
    }

    #[test]
    fn artist_prefix_is_removed_only_when_it_is_the_artist() {
        let artists = vec!["Daft Punk".to_owned()];
        assert_eq!(
            strip_artist_prefix("Daft Punk - Instant Crush (Official Video)", &artists),
            "Instant Crush (Official Video)"
        );
        assert_eq!(
            strip_artist_prefix("Part 1 - Intro", &artists),
            "Part 1 - Intro"
        );
    }

    #[test]
    fn duration_and_album_weights() {
        let a = Track {
            album: Some(AlbumRef {
                id: None,
                title: "Discovery".into(),
            }),
            ..t("One More Time", "Daft Punk", Some(320_000), TrackKind::Song)
        };
        let far = t("One More Time", "Daft Punk", Some(345_000), TrackKind::Song);
        let near = t("One More Time", "Daft Punk", Some(321_000), TrackKind::Song);
        assert!(score(&a, &near) > score(&a, &far));
        assert!(score(&a, &near) >= AUTO_MATCH);
        let candidates = [far.clone(), near.clone()];
        let picked = best_match(&a, &candidates, AUTO_MATCH).unwrap();
        assert_eq!(picked.0.duration_ms, Some(321_000));
    }

    #[test]
    fn probable_duplicates_need_same_song_artist_and_length() {
        let mut a = t(
            "Instant Crush (Official Video)",
            "Daft Punk",
            Some(337_000),
            TrackKind::Video,
        );
        a.video_id = "v1".into();
        let mut b = t("Instant Crush", "daft punk", Some(338_500), TrackKind::Song);
        b.video_id = "s1".into();
        let mut live = t(
            "Instant Crush (Live)",
            "Daft Punk",
            Some(337_000),
            TrackKind::Song,
        );
        live.video_id = "l1".into();
        let mut long = t("Instant Crush", "Daft Punk", Some(400_000), TrackKind::Song);
        long.video_id = "x1".into();
        let mut other = t("Get Lucky", "Daft Punk", Some(337_000), TrackKind::Song);
        other.video_id = "g1".into();
        let list = [(1, &a), (2, &live), (3, &b), (4, &long), (5, &other)];
        assert_eq!(probable_duplicates(&list), [vec![1, 3]]);
        // The same id twice is an exact duplicate, not a probable one.
        assert!(probable_duplicates(&[(1, &a), (2, &a)]).is_empty());
    }

    fn song(title: &str, artists: &[&str], secs: u64, video: bool) -> Song {
        Song {
            title: title.into(),
            artists: artists.iter().map(|a| (*a).to_owned()).collect(),
            album: None,
            duration_ms: Some(secs * 1000),
            is_video: video,
        }
    }

    /// Pairs that must match automatically (same recording).
    #[test]
    fn real_cases_that_match() {
        let cases = [
            // Remaster labels in different places.
            (
                song(
                    "Bohemian Rhapsody - Remastered 2011",
                    &["Queen"],
                    354,
                    false,
                ),
                song(
                    "Bohemian Rhapsody (Remastered 2011)",
                    &["Queen"],
                    355,
                    false,
                ),
            ),
            // The music video of a song: artist prefix, label and channel name.
            (
                song("Bohemian Rhapsody", &["Queen"], 354, false),
                song(
                    "Queen – Bohemian Rhapsody (Official Video Remastered)",
                    &["Queen Official"],
                    359,
                    true,
                ),
            ),
            // feat. in the title on one side, in the artist list on the other.
            (
                song("Levitating (feat. DaBaby)", &["Dua Lipa"], 203, false),
                song("Levitating", &["Dua Lipa", "DaBaby"], 203, false),
            ),
            // Punctuation and accents.
            (
                song("Mr. Brightside", &["The Killers"], 222, false),
                song("Mr Brightside", &["The Killers"], 223, false),
            ),
            (
                song("Tití Me Preguntó", &["Bad Bunny"], 243, false),
                song("Titi Me Pregunto", &["Bad Bunny"], 244, false),
            ),
            // Titles in other scripts match themselves.
            (
                song("紅蓮華", &["LiSA"], 239, false),
                song("紅蓮華", &["LiSA"], 240, false),
            ),
            // " - Topic" channels and "Official Audio".
            (
                song("Blinding Lights", &["The Weeknd"], 200, false),
                song(
                    "Blinding Lights (Official Audio)",
                    &["The Weeknd - Topic"],
                    201,
                    true,
                ),
            ),
        ];
        for (a, b) in cases {
            let s = score_songs(&a, &b);
            assert!(s >= AUTO_MATCH, "{} ↔ {}: {s}", a.title, b.title);
        }
    }

    /// Pairs that must never match automatically (different recordings or songs).
    #[test]
    fn real_cases_that_do_not_match() {
        let cases = [
            (
                song("Despacito", &["Luis Fonsi", "Daddy Yankee"], 229, false),
                song(
                    "Despacito - Remix",
                    &["Luis Fonsi", "Daddy Yankee", "Justin Bieber"],
                    228,
                    false,
                ),
            ),
            // The known F2 case: a solo "pop version" is another recording.
            (
                song("Despacito", &["Luis Fonsi", "Daddy Yankee"], 229, false),
                song("Despacito (Versión Pop)", &["Luis Fonsi"], 209, false),
            ),
            (
                song("Die For You", &["The Weeknd"], 260, false),
                song("Die For You - Sped Up", &["The Weeknd"], 208, false),
            ),
            (
                song("Hotel California", &["Eagles"], 391, false),
                song("Hotel California - Live 1976", &["Eagles"], 400, false),
            ),
            // A translated version is a different song (it may go to review).
            (
                song("99 Luftballons", &["Nena"], 233, false),
                song("99 Red Balloons", &["Nena"], 231, false),
            ),
            // Different scripts cannot be matched by text: not found, not a wrong match.
            (
                song("紅蓮華", &["LiSA"], 239, false),
                song("Gurenge", &["LiSA"], 239, false),
            ),
            (
                song("Yesterday", &["The Beatles"], 125, false),
                song("Yesterday", &["Boyz II Men"], 190, false),
            ),
        ];
        for (a, b) in cases {
            let s = score_songs(&a, &b);
            assert!(s < AUTO_MATCH, "{} ↔ {}: {s}", a.title, b.title);
        }
    }

    #[test]
    fn videos_lose_to_the_recording_and_thresholds_decide() {
        let source = song("Instant Crush", &["Daft Punk"], 338, false);
        let candidates = [
            song("Instant Crush (Official Video)", &["Daft Punk"], 338, true),
            song("Instant Crush", &["Daft Punk"], 338, false),
            song("Get Lucky", &["Daft Punk"], 248, false),
        ];
        let ranked = rank(&source, &candidates);
        assert_eq!(ranked[0].index, 1, "the song beats its video: {ranked:?}");
        assert_eq!(ranked[1].index, 0);
        assert!(matches!(decide(&ranked), Decision::Auto(r) if r.index == 1));

        let review = [
            Ranked {
                index: 4,
                score: 0.8,
            },
            Ranked {
                index: 2,
                score: 0.5,
            },
        ];
        assert!(matches!(decide(&review), Decision::Review(top) if top.len() == 2));
        let weak = [Ranked {
            index: 0,
            score: 0.4,
        }];
        assert!(matches!(decide(&weak), Decision::NotFound(top) if top.len() == 1));
        assert_eq!(decide(&[]), Decision::NotFound(Vec::new()));
    }

    #[test]
    fn search_text_is_artist_and_clean_title() {
        let video = song(
            "Queen – Bohemian Rhapsody (Official Video)",
            &["Queen"],
            359,
            true,
        );
        assert_eq!(
            search_text(&query_for(&video, None)),
            "queen bohemian rhapsody"
        );
        let live = song("Hotel California (Live)", &["Eagles"], 430, false);
        assert_eq!(
            search_text(&query_for(&live, None)),
            "eagles hotel california live"
        );
        let q = query_for(&live, Some("USEE10001992"));
        assert_eq!(q.isrc.as_deref(), Some("USEE10001992"));
    }
}
