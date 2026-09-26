//! Song matching (docs/specs/sync.md, "Emparejado de canciones"): text
//! normalization, variant detection and a 0–1 score between two tracks.
//! Used to find the "song" version of a music video (F2) and, later, to
//! match tracks across services (F3).

use sonora_common::Track;
use strsim::jaro_winkler;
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

/// Artist names of a track (main + featured), folded.
fn artist_set(track: &Track, norm: &NormTitle) -> Vec<String> {
    let mut out: Vec<String> = track
        .artists
        .iter()
        .flat_map(|a| split_artists(&a.name))
        .collect();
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
    let (ns, nc) = (
        normalize_title(&source.title),
        normalize_title(&candidate.title),
    );
    let title = sim(&ns.title, &nc.title);
    let artists = artists_sim(&artist_set(source, &ns), &artist_set(candidate, &nc));
    let duration = duration_score(source.duration_ms, candidate.duration_ms);
    let album = match (&source.album, &candidate.album) {
        (Some(a), Some(b)) => Some(sim(&fold(&a.title), &fold(&b.title))),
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
}
