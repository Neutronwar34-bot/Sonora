//! Local mixes (docs/specs/discovery.md): listening data and the pure steps
//! of daily mixes and weekly discovery. Fetching radios is the app's job;
//! everything here is deterministic and testable.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::Connection;
use sonora_common::Track;

use crate::Result;
use crate::search::{TRACK_COLUMNS, track_from_row};

pub const DAY: i64 = 86_400;
/// Plays older than this don't shape the mixes.
pub const WINDOW_DAYS: i64 = 60;
const HALF_LIFE_DAYS: f64 = 14.0;
/// Plays further apart than this start a new session.
const SESSION_GAP_S: i64 = 30 * 60;
/// Artists that shared at least this much (recency-weighted) session time are linked.
const MIN_EDGE: f64 = 0.5;
/// Groups larger than this are split with stricter links.
const MAX_GROUP: usize = 12;
pub const MAX_MIXES: usize = 6;
pub const MIX_SIZE: usize = 50;
/// No artist more than this many times in a row.
pub const MAX_RUN: usize = 3;

#[derive(Debug, Clone, PartialEq)]
pub struct PlayRow {
    pub track_id: String,
    /// Main artist id, or `name:<lowercase name>` when the track has no linked artist.
    pub artist: String,
    pub artist_name: String,
    pub played_at: i64,
    pub skipped: bool,
}

/// Plays since `since` (Unix seconds), oldest first.
pub fn plays_since(conn: &Connection, since: i64) -> Result<Vec<PlayRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT p.track_id, p.played_at, p.skipped, t.artist_names,
                (SELECT a.id || char(31) || a.name FROM track_artists ta
                   JOIN artists a ON a.id = ta.artist_id
                  WHERE ta.track_id = p.track_id ORDER BY ta.position LIMIT 1)
           FROM plays p JOIN tracks t ON t.id = p.track_id
          WHERE p.played_at >= ?1 ORDER BY p.played_at",
    )?;
    let rows = stmt.query_map([since], |r| {
        let names: String = r.get(3)?;
        let linked: Option<String> = r.get(4)?;
        let first_name = names.split(", ").next().unwrap_or("").to_owned();
        let (artist, artist_name) = match linked.as_deref().and_then(|l| l.split_once('\u{1f}')) {
            Some((id, name)) => (id.to_owned(), name.to_owned()),
            None => (format!("name:{}", first_name.to_lowercase()), first_name),
        };
        Ok(PlayRow {
            track_id: r.get(0)?,
            artist,
            artist_name,
            played_at: r.get(1)?,
            skipped: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Library tracks by id, in the given order (unknown ids are skipped).
pub fn tracks_by_ids(conn: &Connection, ids: &[String]) -> Result<Vec<Track>> {
    let sql = format!("SELECT {TRACK_COLUMNS} FROM tracks t WHERE t.id = ?1");
    let mut stmt = conn.prepare_cached(&sql)?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(t) = stmt.query_map([id], track_from_row)?.next().transpose()? {
            out.push(t);
        }
    }
    Ok(out)
}

/// Ids of every track ever played (not skipped).
pub fn heard_track_ids(conn: &Connection) -> Result<HashSet<String>> {
    let mut stmt = conn.prepare_cached("SELECT DISTINCT track_id FROM plays WHERE skipped = 0")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<HashSet<_>>>()?)
}

fn recency(now: i64, at: i64) -> f64 {
    let age_days = (now - at).max(0) as f64 / DAY as f64;
    0.5f64.powf(age_days / HALF_LIFE_DAYS)
}

/// Recency-weighted score per track; skips subtract.
pub fn track_scores(plays: &[PlayRow], now: i64) -> HashMap<String, f64> {
    let mut out: HashMap<String, f64> = HashMap::new();
    for p in plays {
        let w = recency(now, p.played_at);
        *out.entry(p.track_id.clone()).or_default() += if p.skipped { -w } else { w };
    }
    out
}

/// Recency-weighted score per artist; skips subtract.
pub fn artist_scores(plays: &[PlayRow], now: i64) -> HashMap<String, f64> {
    let mut out: HashMap<String, f64> = HashMap::new();
    for p in plays {
        let w = recency(now, p.played_at);
        *out.entry(p.artist.clone()).or_default() += if p.skipped { -w } else { w };
    }
    out
}

/// Listening sessions: runs of plays less than 30 minutes apart.
pub fn sessions(plays: &[PlayRow]) -> Vec<&[PlayRow]> {
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..=plays.len() {
        let split = i == plays.len() || plays[i].played_at - plays[i - 1].played_at > SESSION_GAP_S;
        if split {
            out.push(&plays[start..i]);
            start = i;
        }
    }
    out.retain(|s| !s.is_empty());
    out
}

type Edges = BTreeMap<(String, String), f64>;

/// Co-occurrence of artists in sessions, weighted by the session's recency.
fn cooccurrence(plays: &[PlayRow], now: i64) -> Edges {
    let mut edges = Edges::new();
    for s in sessions(plays) {
        let w = s.last().map_or(0.0, |p| recency(now, p.played_at));
        let artists: Vec<&String> = s
            .iter()
            .filter(|p| !p.skipped)
            .map(|p| &p.artist)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        for (i, a) in artists.iter().enumerate() {
            for b in &artists[i + 1..] {
                *edges.entry(((*a).clone(), (*b).clone())).or_default() += w;
            }
        }
    }
    edges
}

/// Connected components of `nodes` over edges ≥ `min`; oversized ones are
/// split again with a doubled threshold.
fn components(nodes: &[String], edges: &Edges, min: f64) -> Vec<Vec<String>> {
    let index: HashMap<&String, usize> = nodes.iter().enumerate().map(|(i, n)| (n, i)).collect();
    let mut parent: Vec<usize> = (0..nodes.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    for ((a, b), w) in edges {
        if *w < min {
            continue;
        }
        if let (Some(&i), Some(&j)) = (index.get(a), index.get(b)) {
            let (ri, rj) = (root(&mut parent, i), root(&mut parent, j));
            if ri != rj {
                parent[ri] = rj;
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (i, n) in nodes.iter().enumerate() {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push(n.clone());
    }
    let mut out = Vec::new();
    for g in groups.into_values() {
        if g.len() > MAX_GROUP && min < 64.0 {
            out.extend(components(&g, edges, min * 2.0));
        } else {
            out.push(g);
        }
    }
    out
}

/// Artist groups for daily mixes, strongest first (total artist score).
/// Artists with a non-positive score (mostly skipped) are left out.
pub fn artist_groups(plays: &[PlayRow], now: i64) -> Vec<Vec<String>> {
    let scores = artist_scores(plays, now);
    let mut nodes: Vec<String> = scores
        .iter()
        .filter(|(_, s)| **s > 0.0)
        .map(|(a, _)| a.clone())
        .collect();
    nodes.sort();
    let edges = cooccurrence(plays, now);
    let mut groups = components(&nodes, &edges, MIN_EDGE);
    let total = |g: &Vec<String>| {
        g.iter()
            .map(|a| scores.get(a).copied().unwrap_or(0.0))
            .sum::<f64>()
    };
    for g in &mut groups {
        g.sort_by(|a, b| {
            scores
                .get(b)
                .unwrap_or(&0.0)
                .total_cmp(scores.get(a).unwrap_or(&0.0))
        });
    }
    groups.sort_by(|a, b| total(b).total_cmp(&total(a)));
    groups
}

/// Known tracks of a group, best first (positive score only).
pub fn group_tracks(plays: &[PlayRow], group: &[String], now: i64) -> Vec<String> {
    let members: HashSet<&String> = group.iter().collect();
    let scores = track_scores(plays, now);
    let mut ids: Vec<String> = plays
        .iter()
        .filter(|p| members.contains(&p.artist))
        .map(|p| p.track_id.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .filter(|id| scores.get(id).is_some_and(|s| *s > 0.0))
        .collect();
    ids.sort_by(|a, b| scores[b].total_cmp(&scores[a]).then_with(|| a.cmp(b)));
    ids
}

fn main_artist(t: &Track) -> String {
    t.artists.first().map_or_else(String::new, |a| {
        a.id.clone()
            .unwrap_or_else(|| format!("name:{}", a.name.to_lowercase()))
    })
}

/// Reorders so no artist appears more than `max_run` times in a row, when
/// possible: a track that would extend a run swaps with the next one that doesn't.
pub fn limit_runs(mut tracks: Vec<Track>, max_run: usize) -> Vec<Track> {
    for i in 0..tracks.len() {
        if i < max_run {
            continue;
        }
        let a = main_artist(&tracks[i]);
        let run = (i - max_run..i).all(|j| main_artist(&tracks[j]) == a);
        if run && let Some(k) = (i + 1..tracks.len()).find(|&k| main_artist(&tracks[k]) != a) {
            tracks.swap(i, k);
        }
    }
    tracks
}

/// Key of a track's main artist, as `PlayRow::artist` writes it.
pub fn artist_key(t: &Track) -> String {
    match t.artists.first() {
        Some(a) => {
            a.id.clone()
                .unwrap_or_else(|| format!("name:{}", a.name.to_lowercase()))
        }
        None => String::new(),
    }
}

/// Autoplay (T5.7): blends several radios (songs more radios agree on
/// first), drops what was heard lately, the seeds and artists the listener
/// keeps skipping, slips in one of the listener's own songs every
/// `familiar_every`, and avoids runs of one artist.
pub fn autoplay_queue(
    radios: Vec<Vec<Track>>,
    familiar: Vec<Track>,
    exclude: &HashSet<String>,
    banned_artists: &HashSet<String>,
    familiar_every: usize,
    size: usize,
) -> Vec<Track> {
    let mut votes: HashMap<String, usize> = HashMap::new();
    for r in &radios {
        for t in r {
            *votes.entry(t.video_id.clone()).or_default() += 1;
        }
    }
    let longest = radios.iter().map(Vec::len).max().unwrap_or(0);
    let mut order = Vec::new();
    for i in 0..longest {
        for r in &radios {
            if let Some(t) = r.get(i) {
                order.push(t.clone());
            }
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    let ok = |t: &Track, seen: &mut HashSet<String>| {
        !exclude.contains(&t.video_id)
            && !banned_artists.contains(&artist_key(t))
            && seen.insert(t.video_id.clone())
    };
    let mut fresh: Vec<(usize, usize, Track)> = order
        .into_iter()
        .enumerate()
        .filter(|(_, t)| ok(t, &mut seen))
        .map(|(i, t)| (votes.get(&t.video_id).copied().unwrap_or(0), i, t))
        .collect();
    fresh.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut familiar = familiar.into_iter().filter(|t| ok(t, &mut seen));
    let mut out = Vec::with_capacity(size);
    let mut fresh = fresh.into_iter().map(|(_, _, t)| t);
    while out.len() < size {
        let pick = if familiar_every > 0 && (out.len() + 1) % familiar_every == 0 {
            familiar.next().or_else(|| fresh.next())
        } else {
            fresh.next().or_else(|| familiar.next())
        };
        match pick {
            Some(t) => out.push(t),
            None => break,
        }
    }
    limit_runs(out, 2)
}

/// A daily mix: about half known tracks, half fresh ones from radios,
/// alternating, `size` long, without long runs of one artist.
pub fn assemble_mix(known: &[Track], fresh: &[Track], size: usize) -> Vec<Track> {
    let mut seen: HashSet<&str> = HashSet::new();
    let known: Vec<&Track> = known
        .iter()
        .filter(|t| seen.insert(t.video_id.as_str()))
        .collect();
    let fresh: Vec<&Track> = fresh
        .iter()
        .filter(|t| seen.insert(t.video_id.as_str()))
        .collect();
    let half = size / 2;
    // Fill the other half when one side runs short.
    let n_known = known.len().min(size - fresh.len().min(half));
    let n_fresh = fresh.len().min(size - n_known);
    let (mut k, mut f) = (known[..n_known].iter(), fresh[..n_fresh].iter());
    let mut out = Vec::with_capacity(size);
    loop {
        let a = k.next();
        let b = f.next();
        if a.is_none() && b.is_none() {
            break;
        }
        out.extend(a.into_iter().chain(b).map(|t| (*t).clone()));
    }
    limit_runs(out, MAX_RUN)
}

/// Weekly discovery: tracks never heard, from artists not already heavy in
/// the user's listening, at most 2 per artist, radio order kept.
pub fn pick_discoveries(
    candidates: &[Track],
    heard: &HashSet<String>,
    heavy_artists: &HashSet<String>,
    n: usize,
) -> Vec<Track> {
    let mut per_artist: HashMap<String, usize> = HashMap::new();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in candidates {
        if out.len() >= n {
            break;
        }
        let a = main_artist(t);
        if heard.contains(&t.video_id) || heavy_artists.contains(&a) || !seen.insert(&t.video_id) {
            continue;
        }
        let c = per_artist.entry(a).or_default();
        if *c >= 2 {
            continue;
        }
        *c += 1;
        out.push(t.clone());
    }
    limit_runs(out, MAX_RUN)
}

/// Start of the current UTC day and of the current week (Monday), in Unix seconds.
pub fn day_start(now: i64) -> i64 {
    now - now.rem_euclid(DAY)
}

pub fn week_start(now: i64) -> i64 {
    let days = now.div_euclid(DAY);
    // 1970-01-01 was a Thursday: (days + 3) % 7 == 0 on Mondays.
    (days - (days + 3).rem_euclid(7)) * DAY
}

#[cfg(test)]
mod tests {
    use sonora_common::{ArtistRef, TrackKind};

    use super::*;

    const NOW: i64 = 1_760_000_000;

    fn play(track: &str, artist: &str, at: i64, skipped: bool) -> PlayRow {
        PlayRow {
            track_id: track.into(),
            artist: artist.into(),
            artist_name: artist.into(),
            played_at: at,
            skipped,
        }
    }

    fn track(id: &str, artist: &str) -> Track {
        Track {
            video_id: id.into(),
            title: id.into(),
            artists: vec![ArtistRef {
                id: Some(artist.into()),
                name: artist.into(),
            }],
            album: None,
            duration_ms: None,
            thumbnail: None,
            explicit: false,
            kind: TrackKind::Song,
            year: None,
        }
    }

    #[test]
    fn autoplay_blends_radios_and_respects_the_listener() {
        let radios = vec![
            vec![track("a", "x"), track("shared", "y"), track("heard", "z")],
            vec![
                track("shared", "y"),
                track("b", "w"),
                track("skipme", "bad"),
            ],
        ];
        let familiar = vec![track("mine", "x"), track("a", "x")];
        let exclude: HashSet<String> = ["heard".to_owned()].into();
        let banned: HashSet<String> = ["bad".to_owned()].into();
        let got: Vec<String> = autoplay_queue(radios, familiar, &exclude, &banned, 3, 10)
            .into_iter()
            .map(|t| t.video_id)
            .collect();
        // The song both radios agree on leads; one familiar song every third.
        assert_eq!(got, ["shared", "a", "mine", "b"]);
    }

    #[test]
    fn scores_decay_with_a_two_week_half_life_and_skips_subtract() {
        let plays = vec![
            play("a", "A", NOW, false),
            play("b", "B", NOW - 14 * DAY, false),
            play("c", "C", NOW, false),
            play("c", "C", NOW, true),
        ];
        let s = track_scores(&plays, NOW);
        assert!((s["a"] - 1.0).abs() < 1e-9);
        assert!((s["b"] - 0.5).abs() < 1e-9);
        assert!(s["c"].abs() < 1e-9);
    }

    #[test]
    fn sessions_split_after_thirty_minutes() {
        let plays = vec![
            play("a", "A", 0, false),
            play("b", "B", 29 * 60, false),
            play("c", "C", 29 * 60 + 31 * 60, false),
        ];
        let s = sessions(&plays);
        assert_eq!(s.iter().map(|x| x.len()).collect::<Vec<_>>(), [2, 1]);
        assert!(sessions(&[]).is_empty());
    }

    #[test]
    fn artists_listened_together_form_groups() {
        // Two scenes: A+B together (heavier), C+D together, E alone.
        let mut plays = Vec::new();
        for day in 0..5 {
            let t = NOW - day * DAY;
            plays.push(play("a1", "A", t, false));
            plays.push(play("b1", "B", t + 60, false));
            plays.push(play("a2", "A", t + 120, false));
            plays.push(play("c1", "C", t + 4 * 3600, false));
            plays.push(play("d1", "D", t + 4 * 3600 + 60, false));
        }
        plays.push(play("e1", "E", NOW - 20 * DAY, false));
        plays.sort_by_key(|p| p.played_at);
        let groups = artist_groups(&plays, NOW);
        assert_eq!(groups[0], ["A", "B"]);
        let mut second = groups[1].clone();
        second.sort();
        assert_eq!(second, ["C", "D"]);
        assert_eq!(groups[2], ["E"]);
        // Most recent plays weigh a bit more: a2 (last of each session) leads.
        let mut known = group_tracks(&plays, &groups[0], NOW);
        assert_eq!(known[0], "a2");
        known.sort();
        assert_eq!(known, ["a1", "a2", "b1"]);
    }

    #[test]
    fn mixes_alternate_known_and_fresh_and_fill_short_sides() {
        let known: Vec<Track> = (0..40)
            .map(|i| track(&format!("k{i}"), &format!("K{}", i % 5)))
            .collect();
        let fresh: Vec<Track> = (0..10)
            .map(|i| track(&format!("f{i}"), &format!("F{i}")))
            .collect();
        let mix = assemble_mix(&known, &fresh, 50);
        assert_eq!(mix.len(), 50);
        assert_eq!(
            mix.iter().filter(|t| t.video_id.starts_with('f')).count(),
            10
        );
        assert_eq!(
            (mix[0].video_id.as_str(), mix[1].video_id.as_str()),
            ("k0", "f0")
        );
        let ids: HashSet<&str> = mix.iter().map(|t| t.video_id.as_str()).collect();
        assert_eq!(ids.len(), 50, "no duplicates");
        // Plenty of both: exactly half each.
        let fresh: Vec<Track> = (0..40)
            .map(|i| track(&format!("f{i}"), &format!("F{i}")))
            .collect();
        let mix = assemble_mix(&known, &fresh, 50);
        assert_eq!(
            mix.iter().filter(|t| t.video_id.starts_with('k')).count(),
            25
        );
    }

    #[test]
    fn runs_of_one_artist_are_broken_when_possible() {
        let mut ts: Vec<Track> = (0..6).map(|i| track(&format!("a{i}"), "A")).collect();
        ts.push(track("b0", "B"));
        ts.push(track("b1", "B"));
        let out = limit_runs(ts, 3);
        let artists: String = out.iter().map(main_artist).collect();
        assert_eq!(artists, "AAABAAAB");
        // Nothing to swap with: left as is.
        let same: Vec<Track> = (0..5).map(|i| track(&format!("a{i}"), "A")).collect();
        assert_eq!(limit_runs(same.clone(), 3), same);
    }

    #[test]
    fn discoveries_skip_heard_heavy_and_crowded_artists() {
        let cands = vec![
            track("x1", "X"),
            track("x2", "X"),
            track("x3", "X"),
            track("h1", "Heavy"),
            track("old", "Y"),
            track("y1", "Y"),
            track("x1", "X"),
        ];
        let heard = HashSet::from(["old".to_owned()]);
        let heavy = HashSet::from(["Heavy".to_owned()]);
        let got: Vec<String> = pick_discoveries(&cands, &heard, &heavy, 30)
            .into_iter()
            .map(|t| t.video_id)
            .collect();
        assert_eq!(got, ["x1", "x2", "y1"]);
    }

    #[test]
    fn day_and_week_boundaries() {
        // 2025-10-09 08:53:20 UTC is a Thursday.
        assert_eq!(day_start(NOW) % DAY, 0);
        assert!(NOW - day_start(NOW) < DAY);
        let monday = week_start(NOW);
        assert_eq!(NOW - monday, 3 * DAY + (NOW - day_start(NOW)));
        assert_eq!(week_start(monday), monday);
    }
}
