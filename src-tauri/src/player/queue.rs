//! Queue logic (see `docs/specs/player-queue.md`). Pure and deterministic:
//! no I/O, randomness injected, so every `next`/`previous` case is testable.
//!
//! Like Spotify, the user queue ("play next" / "add to queue") plays before
//! the context (album, playlist, search...) continues.

use serde::{Deserialize, Serialize};
use sonora_common::Track;
use specta::Type;

const HISTORY_MAX: usize = 200;
/// `previous` restarts the current track when it has played longer than this.
pub const RESTART_THRESHOLD_MS: u64 = 3_000;

/// Where playback came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlayContext {
    Playlist {
        id: String,
        name: String,
    },
    Album {
        id: String,
        title: String,
    },
    Artist {
        id: String,
        name: String,
    },
    Search {
        query: String,
    },
    Radio {
        seed: String,
    },
    Liked,
    Local,
    /// Ad-hoc list of tracks with no container.
    Tracks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct QueueEntry {
    /// Unique within the session; identifies duplicates of the same track.
    pub entry_id: u32,
    pub track: Track,
    /// Added by smart shuffle (not part of the list the listener played).
    #[serde(default)]
    pub recommended: bool,
}

/// Where the current entry came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Origin {
    User,
    /// Position in `context_order`.
    Context(usize),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Played {
    entry: QueueEntry,
    origin: Origin,
}

/// What the player should do after a navigation call.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// Start this entry from the beginning.
    Play(QueueEntry),
    /// Seek the current entry to 0.
    Restart,
    /// Nothing left to play.
    Stop,
}

/// Minimal xorshift so shuffle is reproducible in tests (and needs no dependency).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rng(u64);

impl Rng {
    pub fn seeded(seed: u64) -> Self {
        Self(seed.max(1))
    }

    pub fn from_time() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        Self::seeded(nanos ^ 0x9E37_79B9_7F4A_7C15)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// Uniform in `0..n` (n > 0).
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Queue {
    pub context: Option<PlayContext>,
    context_items: Vec<QueueEntry>,
    /// Effective play order (indices into `context_items`); a permutation when shuffling.
    context_order: Vec<usize>,
    /// Position in `context_order` of the last context item played.
    cursor: Option<usize>,
    user_queue: Vec<QueueEntry>,
    history: Vec<Played>,
    current: Option<Played>,
    pub shuffle: bool,
    /// Smart shuffle (like Spotify's): recommendations blended into the list.
    #[serde(default)]
    pub smart: bool,
    pub repeat: RepeatMode,
    next_id: u32,
    rng: Rng,
}

impl Default for Queue {
    fn default() -> Self {
        Self::new(Rng::from_time())
    }
}

impl Queue {
    pub fn new(rng: Rng) -> Self {
        Self {
            context: None,
            context_items: Vec::new(),
            context_order: Vec::new(),
            cursor: None,
            user_queue: Vec::new(),
            history: Vec::new(),
            current: None,
            shuffle: false,
            smart: false,
            repeat: RepeatMode::Off,
            next_id: 1,
            rng,
        }
    }

    fn entries(&mut self, tracks: Vec<Track>) -> Vec<QueueEntry> {
        tracks
            .into_iter()
            .map(|track| {
                let entry_id = self.next_id;
                self.next_id = self.next_id.wrapping_add(1).max(1);
                QueueEntry {
                    entry_id,
                    track,
                    recommended: false,
                }
            })
            .collect()
    }

    pub fn current(&self) -> Option<&QueueEntry> {
        self.current.as_ref().map(|p| &p.entry)
    }

    fn push_history(&mut self) {
        if let Some(cur) = self.current.take() {
            self.history.push(cur);
            if self.history.len() > HISTORY_MAX {
                self.history.remove(0);
            }
        }
    }

    /// Order with `first` at position 0 and the rest shuffled.
    fn shuffled_order(&mut self, first: usize) -> Vec<usize> {
        let mut rest: Vec<usize> = (0..self.context_items.len())
            .filter(|i| *i != first)
            .collect();
        self.rng.shuffle(&mut rest);
        let mut order: Vec<usize> = std::iter::once(first).chain(rest).collect();
        self.spread_artists(&mut order);
        order
    }

    /// Smart shuffle: avoids two tracks by the same (main) artist in a row
    /// when another track can take the slot. Greedy, keeps the first entry.
    fn spread_artists(&self, order: &mut [usize]) {
        let artist = |i: usize| {
            self.context_items[i]
                .track
                .artists
                .first()
                .map(|a| a.name.to_lowercase())
        };
        for i in 1..order.len() {
            let prev = artist(order[i - 1]);
            if prev.is_none() || artist(order[i]) != prev {
                continue;
            }
            if let Some(j) = (i + 1..order.len()).find(|&j| artist(order[j]) != prev) {
                order.swap(i, j);
            }
        }
    }

    /// Autoplay: when the context runs out, continue with radio tracks (the
    /// current entry and the user queue stay as they are).
    pub fn continue_with_radio(&mut self, seed: String, tracks: Vec<Track>) {
        if tracks.is_empty() {
            return;
        }
        self.context = Some(PlayContext::Radio { seed });
        self.context_items = self.entries(tracks);
        self.context_order = (0..self.context_items.len()).collect();
        self.cursor = None;
    }

    /// Replaces the context and starts at `start` (the user queue is kept).
    pub fn play(&mut self, context: PlayContext, tracks: Vec<Track>, start: usize) -> Step {
        if tracks.is_empty() {
            return Step::Stop;
        }
        let start = start.min(tracks.len() - 1);
        self.push_history();
        self.context = Some(context);
        self.context_items = self.entries(tracks);
        self.context_order = if self.shuffle {
            self.shuffled_order(start)
        } else {
            (0..self.context_items.len()).collect()
        };
        let pos = self
            .context_order
            .iter()
            .position(|i| *i == start)
            .unwrap_or(0);
        self.cursor = Some(pos);
        let entry = self.context_items[start].clone();
        self.current = Some(Played {
            entry: entry.clone(),
            origin: Origin::Context(pos),
        });
        Step::Play(entry)
    }

    /// Advances. `auto` is true when the previous track ended by itself
    /// (repeat One replays it; a manual "next" always moves on).
    pub fn next(&mut self, auto: bool) -> Step {
        if auto
            && self.repeat == RepeatMode::One
            && let Some(cur) = &self.current
        {
            return Step::Play(cur.entry.clone());
        }
        if !self.user_queue.is_empty() {
            let entry = self.user_queue.remove(0);
            self.push_history();
            self.current = Some(Played {
                entry: entry.clone(),
                origin: Origin::User,
            });
            return Step::Play(entry);
        }
        let len = self.context_order.len();
        if len == 0 {
            return self.stop();
        }
        let next_pos = match self.cursor {
            Some(c) if c + 1 < len => c + 1,
            None => 0,
            Some(_) if self.repeat != RepeatMode::Off => {
                if self.shuffle {
                    // New permutation for the next lap, avoiding an immediate repeat.
                    let last = self.context_order[len - 1];
                    let first = (0..len).find(|i| *i != last).unwrap_or(last);
                    self.context_order = self.shuffled_order(first);
                }
                0
            }
            Some(_) => return self.stop(),
        };
        self.cursor = Some(next_pos);
        let entry = self.context_items[self.context_order[next_pos]].clone();
        self.push_history();
        self.current = Some(Played {
            entry: entry.clone(),
            origin: Origin::Context(next_pos),
        });
        Step::Play(entry)
    }

    fn stop(&mut self) -> Step {
        self.push_history();
        Step::Stop
    }

    /// Goes back: restarts the current track after 3 s, otherwise returns to
    /// the previous one in history (or restarts when there is none).
    pub fn previous(&mut self, position_ms: u64) -> Step {
        if position_ms > RESTART_THRESHOLD_MS || self.history.is_empty() {
            return if self.current.is_some() {
                Step::Restart
            } else {
                Step::Stop
            };
        }
        let Some(prev) = self.history.pop() else {
            return Step::Restart;
        };
        // Un-play the current entry so "next" returns to it.
        if let Some(cur) = self.current.take() {
            match cur.origin {
                Origin::User => self.user_queue.insert(0, cur.entry),
                Origin::Context(pos) => self.cursor = pos.checked_sub(1),
            }
        }
        if let Origin::Context(pos) = prev.origin {
            // The context may have been replaced since: only restore a valid cursor.
            if pos < self.context_order.len() {
                self.cursor = Some(pos);
            }
        }
        let entry = prev.entry.clone();
        self.current = Some(prev);
        Step::Play(entry)
    }

    /// Smart shuffle: `recs` go into the upcoming order, one every `every`
    /// songs of the list.
    pub fn blend_in(&mut self, recs: Vec<Track>, every: usize) {
        if recs.is_empty() || self.context_items.is_empty() {
            return;
        }
        let have: std::collections::HashSet<String> = self
            .context_items
            .iter()
            .map(|e| e.track.video_id.clone())
            .collect();
        let recs: Vec<Track> = recs
            .into_iter()
            .filter(|t| !have.contains(&t.video_id))
            .collect();
        let mut entries = self.entries(recs);
        for e in &mut entries {
            e.recommended = true;
        }
        let first_new = self.context_items.len();
        self.context_items.extend(entries);
        let start = self.cursor.map_or(0, |c| c + 1);
        let every = every.max(1);
        for (k, idx) in (first_new..self.context_items.len()).enumerate() {
            let at = (start + every * (k + 1) + k).min(self.context_order.len());
            self.context_order.insert(at, idx);
        }
    }

    /// Takes the smart shuffle's songs out of what comes next.
    pub fn remove_upcoming_recommended(&mut self) {
        let keep_until = self.cursor.map_or(0, |c| c + 1);
        let items = &self.context_items;
        let mut order: Vec<usize> =
            self.context_order[..keep_until.min(self.context_order.len())].to_vec();
        order.extend(
            self.context_order
                .iter()
                .skip(keep_until)
                .copied()
                .filter(|i| !items.get(*i).is_some_and(|e| e.recommended)),
        );
        self.context_order = order;
    }

    /// Turns shuffle on (keeping the current track first) or off (natural order).
    pub fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle {
            return;
        }
        self.shuffle = on;
        if !on {
            self.smart = false;
        }
        if self.context_items.is_empty() {
            return;
        }
        let current_idx = match self.current.as_ref().map(|c| c.origin) {
            Some(Origin::Context(pos)) => self.context_order.get(pos).copied(),
            _ => self.cursor.and_then(|c| self.context_order.get(c).copied()),
        };
        if on {
            let first = current_idx.unwrap_or(0);
            self.context_order = self.shuffled_order(first);
            self.cursor = current_idx.map(|_| 0);
        } else {
            // The list's own order, without smart shuffle's songs (the one
            // playing stays where it is).
            let items = &self.context_items;
            self.context_order = (0..items.len())
                .filter(|i| !items[*i].recommended || Some(*i) == current_idx)
                .collect();
            self.cursor = current_idx.and_then(|c| self.context_order.iter().position(|i| *i == c));
        }
        if let Some(Played {
            origin: Origin::Context(pos),
            ..
        }) = &mut self.current
            && let Some(c) = self.cursor
        {
            *pos = c;
        }
    }

    pub fn set_repeat(&mut self, mode: RepeatMode) {
        self.repeat = mode;
    }

    /// Inserts at the front of the user queue (keeping the given order).
    pub fn play_next(&mut self, tracks: Vec<Track>) {
        let entries = self.entries(tracks);
        self.user_queue.splice(0..0, entries);
    }

    pub fn add_to_queue(&mut self, tracks: Vec<Track>) {
        let entries = self.entries(tracks);
        self.user_queue.extend(entries);
    }

    /// Removes upcoming entries (user queue or context) by id.
    pub fn remove(&mut self, entry_ids: &[u32]) {
        self.user_queue.retain(|e| !entry_ids.contains(&e.entry_id));
        let from = self.cursor.map_or(0, |c| c + 1);
        let items = &self.context_items;
        let upcoming: Vec<usize> = self.context_order[from.min(self.context_order.len())..]
            .iter()
            .copied()
            .filter(|i| !entry_ids.contains(&items[*i].entry_id))
            .collect();
        self.context_order
            .truncate(from.min(self.context_order.len()));
        self.context_order.extend(upcoming);
    }

    /// Moves a user-queue entry to `index` within the user queue.
    pub fn move_entry(&mut self, entry_id: u32, index: usize) -> bool {
        let Some(from) = self.user_queue.iter().position(|e| e.entry_id == entry_id) else {
            return false;
        };
        let entry = self.user_queue.remove(from);
        let index = index.min(self.user_queue.len());
        self.user_queue.insert(index, entry);
        true
    }

    /// Replaces everything after the current track with `tracks`, in this
    /// order (a Jam's shared queue). The current track keeps playing.
    pub fn replace_upcoming(&mut self, tracks: Vec<Track>) {
        self.user_queue.clear();
        self.context_items = self.entries(tracks);
        self.context_order = (0..self.context_items.len()).collect();
        self.cursor = None;
        if let Some(cur) = &mut self.current {
            // "Previous" must not restore a cursor into the old list.
            cur.origin = Origin::User;
        }
    }

    pub fn clear_user_queue(&mut self) {
        self.user_queue.clear();
    }

    /// The user queue, in play order.
    pub fn user_queue(&self) -> &[QueueEntry] {
        &self.user_queue
    }

    /// Upcoming context entries (after the cursor), in play order.
    pub fn upcoming_context(&self) -> impl Iterator<Item = &QueueEntry> {
        let from = self
            .cursor
            .map_or(0, |c| c + 1)
            .min(self.context_order.len());
        self.context_order[from..]
            .iter()
            .map(|i| &self.context_items[*i])
    }

    /// The next `n` entries that `next(false)` would play, in order.
    /// The entry an automatic advance (track ended) would play, without
    /// changing anything. Same result as the next `next(true)` call, since the
    /// shuffle generator is cloned too.
    pub fn peek_auto_next(&self) -> Option<QueueEntry> {
        match self.clone().next(true) {
            Step::Play(entry) => Some(entry),
            Step::Restart | Step::Stop => None,
        }
    }

    pub fn peek_next(&self, n: usize) -> Vec<&QueueEntry> {
        self.user_queue
            .iter()
            .chain(self.upcoming_context())
            .take(n)
            .collect()
    }

    pub fn has_previous(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn has_next(&self) -> bool {
        !self.user_queue.is_empty()
            || self.upcoming_context().next().is_some()
            || (self.repeat != RepeatMode::Off && !self.context_items.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use sonora_common::TrackKind;

    use super::*;

    fn t(id: &str) -> Track {
        Track {
            video_id: id.into(),
            title: id.into(),
            artists: vec![],
            album: None,
            duration_ms: Some(200_000),
            thumbnail: None,
            explicit: false,
            kind: TrackKind::Song,
            year: None,
        }
    }

    fn tracks(ids: &[&str]) -> Vec<Track> {
        ids.iter().map(|i| t(i)).collect()
    }

    fn id(step: &Step) -> &str {
        match step {
            Step::Play(e) => &e.track.video_id,
            Step::Restart => "<restart>",
            Step::Stop => "<stop>",
        }
    }

    fn q() -> Queue {
        Queue::new(Rng::seeded(42))
    }

    fn album(q: &mut Queue, start: usize) -> Step {
        q.play(
            PlayContext::Album {
                id: "a".into(),
                title: "A".into(),
            },
            tracks(&["1", "2", "3", "4"]),
            start,
        )
    }

    #[test]
    fn smart_shuffle_blends_recommendations_and_takes_them_out() {
        let mut q = Queue::new(Rng::seeded(7));
        let list: Vec<Track> = (0..8).map(|i| t(&format!("s{i}"))).collect();
        q.play(PlayContext::Tracks, list, 0);
        q.set_shuffle(true);
        q.smart = true;
        q.blend_in(vec![t("r1"), t("r2"), t("s3")], 3);
        let upcoming: Vec<(String, bool)> = q
            .upcoming_context()
            .map(|e| (e.track.video_id.clone(), e.recommended))
            .collect();
        // The list's own song "s3" is not added twice.
        assert_eq!(upcoming.iter().filter(|(_, r)| *r).count(), 2);
        // One recommendation after every three songs of the list.
        assert!(upcoming[3].1 && upcoming[7].1, "{upcoming:?}");
        q.remove_upcoming_recommended();
        assert!(q.upcoming_context().all(|e| !e.recommended));
        q.blend_in(vec![t("r3")], 2);
        q.set_shuffle(false);
        assert!(!q.smart);
        assert!(q.upcoming_context().all(|e| !e.recommended));
    }

    #[test]
    fn smart_shuffle_separates_same_artist_tracks() {
        let mut q = q();
        let tracks: Vec<Track> = (0..12)
            .map(|i| {
                let mut tr = t(&format!("s{i}"));
                // Two artists, 6 tracks each: a perfect alternation exists.
                tr.artists = vec![sonora_common::ArtistRef {
                    id: None,
                    name: if i % 2 == 0 { "A".into() } else { "B".into() },
                }];
                tr
            })
            .collect();
        q.set_shuffle(true);
        q.play(
            PlayContext::Album {
                id: "a".into(),
                title: "A".into(),
            },
            tracks,
            0,
        );
        let mut seen = vec![q.current().unwrap().track.artists[0].name.clone()];
        while let Step::Play(e) = q.next(true) {
            seen.push(e.track.artists[0].name.clone());
        }
        assert_eq!(seen.len(), 12);
        assert!(seen.windows(2).all(|w| w[0] != w[1]), "{seen:?}");
    }

    #[test]
    fn radio_continues_after_the_context() {
        let mut q = q();
        album(&mut q, 3);
        assert!(q.peek_auto_next().is_none());
        q.continue_with_radio("Radio de 4".into(), tracks(&["r1", "r2"]));
        assert_eq!(id(&q.next(true)), "r1");
        assert_eq!(id(&q.next(true)), "r2");
        assert!(matches!(q.context, Some(PlayContext::Radio { .. })));
        // Back goes to the last album track.
        assert_eq!(id(&q.previous(0)), "r1");
    }

    #[test]
    fn peek_auto_next_predicts_the_automatic_advance() {
        // Every combination the gapless preload can meet: in order, shuffled,
        // repeat all/one, user queue, and the end of the context.
        for (shuffle, repeat) in [
            (false, RepeatMode::Off),
            (true, RepeatMode::Off),
            (false, RepeatMode::All),
            (true, RepeatMode::All),
            (false, RepeatMode::One),
        ] {
            let mut q = q();
            album(&mut q, 0);
            q.set_shuffle(shuffle);
            q.set_repeat(repeat);
            q.play_next(tracks(&["u1"]));
            for _ in 0..10 {
                let predicted = q.peek_auto_next().map(|e| e.track.video_id);
                let step = q.next(true);
                let actual = match &step {
                    Step::Play(e) => Some(e.track.video_id.clone()),
                    _ => None,
                };
                assert_eq!(predicted, actual, "shuffle={shuffle} repeat={repeat:?}");
                if actual.is_none() {
                    break;
                }
            }
        }
    }

    #[test]
    fn plays_context_in_order_then_stops() {
        let mut q = q();
        assert_eq!(id(&album(&mut q, 0)), "1");
        assert_eq!(id(&q.next(true)), "2");
        assert_eq!(id(&q.next(false)), "3");
        assert_eq!(id(&q.next(true)), "4");
        assert_eq!(q.next(true), Step::Stop);
    }

    #[test]
    fn starting_mid_context() {
        let mut q = q();
        assert_eq!(id(&album(&mut q, 2)), "3");
        assert_eq!(id(&q.next(true)), "4");
        assert_eq!(q.next(true), Step::Stop);
    }

    #[test]
    fn user_queue_plays_before_context_and_play_next_goes_first() {
        let mut q = q();
        album(&mut q, 0);
        q.add_to_queue(tracks(&["q1", "q2"]));
        q.play_next(tracks(&["n1"]));
        let order: Vec<String> = (0..6).map(|_| id(&q.next(true)).to_owned()).collect();
        assert_eq!(order, ["n1", "q1", "q2", "2", "3", "4"]);
    }

    #[test]
    fn new_context_keeps_user_queue() {
        let mut q = q();
        album(&mut q, 0);
        q.add_to_queue(tracks(&["q1"]));
        q.play(PlayContext::Liked, tracks(&["x", "y"]), 0);
        assert_eq!(id(&q.next(true)), "q1");
        assert_eq!(id(&q.next(true)), "y");
    }

    #[test]
    fn repeat_all_wraps_around() {
        let mut q = q();
        album(&mut q, 2);
        q.set_repeat(RepeatMode::All);
        assert_eq!(id(&q.next(true)), "4");
        assert_eq!(id(&q.next(true)), "1");
        assert_eq!(id(&q.next(false)), "2");
    }

    #[test]
    fn repeat_one_replays_on_auto_but_manual_next_moves_on() {
        let mut q = q();
        album(&mut q, 0);
        q.set_repeat(RepeatMode::One);
        assert_eq!(id(&q.next(true)), "1");
        assert_eq!(id(&q.next(true)), "1");
        assert_eq!(id(&q.next(false)), "2");
    }

    #[test]
    fn repeat_one_manual_next_at_end_wraps_like_all() {
        let mut q = q();
        album(&mut q, 3);
        q.set_repeat(RepeatMode::One);
        assert_eq!(id(&q.next(false)), "1");
    }

    #[test]
    fn previous_restarts_after_three_seconds() {
        let mut q = q();
        album(&mut q, 0);
        q.next(true);
        assert_eq!(q.previous(3_001), Step::Restart);
        assert_eq!(id(&q.previous(2_000)), "1");
    }

    #[test]
    fn previous_without_history_restarts() {
        let mut q = q();
        album(&mut q, 1);
        assert_eq!(q.previous(0), Step::Restart);
    }

    #[test]
    fn previous_then_next_returns_to_the_same_track() {
        let mut q = q();
        album(&mut q, 0);
        q.next(true); // 2
        q.next(true); // 3
        assert_eq!(id(&q.previous(0)), "2");
        assert_eq!(id(&q.previous(0)), "1");
        assert_eq!(id(&q.next(false)), "2");
        assert_eq!(id(&q.next(false)), "3");
        assert_eq!(id(&q.next(false)), "4");
    }

    #[test]
    fn previous_over_a_user_queued_track_requeues_it() {
        let mut q = q();
        album(&mut q, 0);
        q.add_to_queue(tracks(&["q1"]));
        assert_eq!(id(&q.next(false)), "q1");
        assert_eq!(id(&q.previous(0)), "1");
        assert_eq!(id(&q.next(false)), "q1");
        assert_eq!(id(&q.next(false)), "2");
    }

    #[test]
    fn previous_into_a_user_track_then_next_resumes_context() {
        let mut q = q();
        album(&mut q, 0);
        q.add_to_queue(tracks(&["q1"]));
        q.next(false); // q1
        q.next(false); // 2
        assert_eq!(id(&q.previous(0)), "q1");
        assert_eq!(id(&q.next(false)), "2");
        assert_eq!(id(&q.next(false)), "3");
    }

    #[test]
    fn shuffle_keeps_current_and_plays_everything_once() {
        let mut q = q();
        album(&mut q, 1);
        q.set_shuffle(true);
        assert_eq!(q.current().map(|e| e.track.video_id.as_str()), Some("2"));
        let mut seen: Vec<String> = (0..3).map(|_| id(&q.next(true)).to_owned()).collect();
        assert_eq!(q.next(true), Step::Stop);
        seen.sort();
        assert_eq!(seen, ["1", "3", "4"]);
    }

    #[test]
    fn shuffle_off_restores_natural_order_after_current() {
        let mut q = q();
        album(&mut q, 0);
        q.set_shuffle(true);
        let second = id(&q.next(true)).to_owned();
        q.set_shuffle(false);
        let rest: Vec<String> = std::iter::from_fn(|| match q.next(true) {
            Step::Play(e) => Some(e.track.video_id),
            _ => None,
        })
        .collect();
        let expected: Vec<String> = ["1", "2", "3", "4"]
            .iter()
            .skip_while(|x| **x != second)
            .skip(1)
            .map(|s| s.to_string())
            .collect();
        assert_eq!(rest, expected);
    }

    #[test]
    fn shuffle_on_play_starts_with_chosen_track() {
        let mut q = q();
        q.set_shuffle(true);
        assert_eq!(id(&album(&mut q, 3)), "4");
        let mut rest: Vec<String> = (0..3).map(|_| id(&q.next(true)).to_owned()).collect();
        rest.sort();
        assert_eq!(rest, ["1", "2", "3"]);
    }

    #[test]
    fn shuffle_with_repeat_all_reshuffles_each_lap() {
        let mut q = q();
        q.set_shuffle(true);
        q.set_repeat(RepeatMode::All);
        album(&mut q, 0);
        let lap: Vec<String> = (0..8).map(|_| id(&q.next(true)).to_owned()).collect();
        for w in lap.windows(2) {
            assert_ne!(w[0], w[1], "no immediate repeat across laps: {lap:?}");
        }
    }

    #[test]
    fn remove_and_move_entries() {
        let mut q = q();
        album(&mut q, 0);
        q.add_to_queue(tracks(&["a", "b", "c"]));
        let ids: Vec<u32> = q.user_queue().iter().map(|e| e.entry_id).collect();
        assert!(q.move_entry(ids[2], 0));
        let order: Vec<&str> = q
            .user_queue()
            .iter()
            .map(|e| e.track.video_id.as_str())
            .collect();
        assert_eq!(order, ["c", "a", "b"]);
        let ctx3 = q.upcoming_context().nth(1).map(|e| e.entry_id).unwrap();
        q.remove(&[ids[1], ctx3]);
        let next: Vec<&str> = q
            .peek_next(10)
            .iter()
            .map(|e| e.track.video_id.as_str())
            .collect();
        assert_eq!(next, ["c", "a", "2", "4"]);
        q.clear_user_queue();
        assert_eq!(q.peek_next(1)[0].track.video_id, "2");
    }

    #[test]
    fn duplicates_get_distinct_entry_ids() {
        let mut q = q();
        q.add_to_queue(tracks(&["x", "x"]));
        let u = q.user_queue();
        assert_ne!(u[0].entry_id, u[1].entry_id);
    }

    #[test]
    fn empty_context_and_queue_stop() {
        let mut q = q();
        assert_eq!(q.next(true), Step::Stop);
        assert_eq!(q.previous(0), Step::Stop);
        assert_eq!(q.play(PlayContext::Tracks, vec![], 0), Step::Stop);
    }

    #[test]
    fn serde_roundtrip_preserves_position() {
        let mut q = q();
        album(&mut q, 1);
        q.add_to_queue(tracks(&["q1"]));
        let json = serde_json::to_string(&q).unwrap();
        let mut back: Queue = serde_json::from_str(&json).unwrap();
        assert_eq!(back.current().unwrap().track.video_id, "2");
        assert_eq!(id(&back.next(true)), "q1");
        assert_eq!(id(&back.next(true)), "3");
    }

    #[test]
    fn a_jam_queue_replaces_whats_next_but_not_the_current_song() {
        let mut q = q();
        q.set_shuffle(true);
        album(&mut q, 1);
        q.add_to_queue(tracks(&["q1"]));
        q.replace_upcoming(tracks(&["j1", "j2"]));
        assert_eq!(q.current().unwrap().track.video_id, "2");
        let next: Vec<_> = q
            .peek_next(5)
            .iter()
            .map(|e| e.track.video_id.clone())
            .collect();
        assert_eq!(next, ["j1", "j2"]);
        assert_eq!(id(&q.next(false)), "j1");
        assert_eq!(id(&q.previous(0)), "2");
        assert_eq!(id(&q.next(false)), "j1");
        assert_eq!(id(&q.next(false)), "j2");
    }
}
