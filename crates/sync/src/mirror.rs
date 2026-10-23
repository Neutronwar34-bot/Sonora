//! Two-way mirror between Sonora and the base platform
//! (docs/specs/base-platform.md): a three-way merge against the state both
//! sides had after the last sync, so changes made on either side (while the
//! app was closed, or on the phone) are kept and applied to the other.
//!
//! Items are compared by a key that is the same on both sides (the remote
//! id when the track has an equivalent there).

use std::collections::HashSet;
use std::hash::Hash;

/// Result of merging an ordered list (a playlist).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListMerge<K> {
    /// The merged list: what both sides must end up with.
    pub merged: Vec<K>,
    /// To add on the remote side (added locally since the last sync).
    pub push_add: Vec<K>,
    /// To remove on the remote side (removed locally since the last sync).
    pub push_remove: Vec<K>,
    /// Whether the local list differs from `merged`.
    pub local_changed: bool,
    /// Whether the remote list differs from `merged` (beyond adds/removes:
    /// then the remote order must be rewritten).
    pub remote_reordered: bool,
}

/// Merges a playlist. `base` is the list after the last sync (empty the
/// first time: then both sides are united, remote first).
///
/// Rules: an item removed on either side is removed; items added on either
/// side are added (remote ones where they are, local ones at the end); the
/// order is the remote one, unless only the local side was reordered.
pub fn merge_list<K: Clone + Eq + Hash>(base: &[K], local: &[K], remote: &[K]) -> ListMerge<K> {
    let base_set: HashSet<&K> = base.iter().collect();
    let local_set: HashSet<&K> = local.iter().collect();
    let remote_set: HashSet<&K> = remote.iter().collect();
    let removed_locally: HashSet<&K> = base.iter().filter(|k| !local_set.contains(k)).collect();
    let removed_remotely: HashSet<&K> = base.iter().filter(|k| !remote_set.contains(k)).collect();
    let keep = |k: &K| !removed_locally.contains(k) && !removed_remotely.contains(k);

    // The local order wins only when the remote side kept the base order.
    let remote_kept_order = remote
        .iter()
        .filter(|k| base_set.contains(k))
        .eq(base.iter().filter(|k| remote_set.contains(k)));
    let local_reordered = !local
        .iter()
        .filter(|k| base_set.contains(k))
        .eq(base.iter().filter(|k| local_set.contains(k)));
    let (first, second) = if remote_kept_order && local_reordered && !base.is_empty() {
        (local, remote)
    } else {
        (remote, local)
    };

    let mut seen = HashSet::new();
    let mut merged = Vec::new();
    for k in first.iter().chain(second.iter()) {
        if keep(k) && seen.insert(k.clone()) {
            merged.push(k.clone());
        }
    }

    let push_add: Vec<K> = merged
        .iter()
        .filter(|k| !remote_set.contains(k))
        .cloned()
        .collect();
    let merged_set: HashSet<&K> = merged.iter().collect();
    let push_remove: Vec<K> = remote
        .iter()
        .filter(|k| !merged_set.contains(k))
        .cloned()
        .collect::<Vec<_>>();
    // After adds and removes, the remote list is its survivors then the adds.
    let expected_remote: Vec<&K> = remote
        .iter()
        .filter(|k| merged_set.contains(k))
        .chain(push_add.iter())
        .collect();
    let remote_reordered = !expected_remote.iter().copied().eq(merged.iter());
    let local_changed = local != merged.as_slice();
    ListMerge {
        merged,
        push_add,
        push_remove,
        local_changed,
        remote_reordered,
    }
}

/// Result of merging a set (likes, saved albums, followed artists).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetMerge<K> {
    pub merged: Vec<K>,
    pub push_add: Vec<K>,
    pub push_remove: Vec<K>,
    pub pull_add: Vec<K>,
    pub pull_remove: Vec<K>,
}

/// Merges a set: removals on either side win over the base; additions on
/// either side are kept. With an empty base both sides are united.
pub fn merge_set<K: Clone + Eq + Hash + Ord>(base: &[K], local: &[K], remote: &[K]) -> SetMerge<K> {
    let b: HashSet<&K> = base.iter().collect();
    let l: HashSet<&K> = local.iter().collect();
    let r: HashSet<&K> = remote.iter().collect();
    let mut merged: Vec<K> = l
        .union(&r)
        .filter(|k| !(b.contains(*k) && (!l.contains(*k) || !r.contains(*k))))
        .map(|k| (*k).clone())
        .collect();
    merged.sort();
    let m: HashSet<&K> = merged.iter().collect();
    let sorted = |mut v: Vec<K>| {
        v.sort();
        v
    };
    SetMerge {
        push_add: sorted(m.difference(&r).map(|k| (*k).clone()).collect()),
        push_remove: sorted(r.difference(&m).map(|k| (*k).clone()).collect()),
        pull_add: sorted(m.difference(&l).map(|k| (*k).clone()).collect()),
        pull_remove: sorted(l.difference(&m).map(|k| (*k).clone()).collect()),
        merged,
    }
}

/// What an add-only sync does: each side gets what the other added since the
/// last run, and nothing ever leaves either side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddOnly<K> {
    /// To add on the remote side (added here, not there, not in the base).
    pub push: Vec<K>,
    /// To add here (added there, not here, not in the base).
    pub pull: Vec<K>,
    /// The base for the next run: everything on either side now.
    pub base: Vec<K>,
}

/// The add-only merge Sonora's syncs use. An item missing on one side is
/// never removed from the other: it may have been removed by the user, but
/// it may as well be a song that could not be read or matched this time
/// (that is how a cut list once unliked thousands of songs, 2026-10-04).
/// An item in the base but missing on one side is left as it is there.
/// Order: local items first, then remote ones; no duplicates.
pub fn add_only<K: Clone + Eq + Hash>(base: &[K], local: &[K], remote: &[K]) -> AddOnly<K> {
    let b: HashSet<&K> = base.iter().collect();
    let l: HashSet<&K> = local.iter().collect();
    let r: HashSet<&K> = remote.iter().collect();
    let mut seen: HashSet<&K> = HashSet::new();
    let push = local
        .iter()
        .filter(|k| !r.contains(k) && !b.contains(k) && seen.insert(k))
        .cloned()
        .collect();
    let mut seen: HashSet<&K> = HashSet::new();
    let pull = remote
        .iter()
        .filter(|k| !l.contains(k) && !b.contains(k) && seen.insert(k))
        .cloned()
        .collect();
    let mut seen: HashSet<&K> = HashSet::new();
    let base = local
        .iter()
        .chain(remote)
        .filter(|k| seen.insert(k))
        .cloned()
        .collect();
    AddOnly { push, pull, base }
}

/// Which side changed a text field (name, description) since the base.
pub fn merge_text<'a>(base: &'a str, local: &'a str, remote: &'a str) -> &'a str {
    if local != base && remote == base {
        local
    } else {
        remote
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(s: &[&str]) -> Vec<String> {
        s.iter().map(|x| (*x).to_owned()).collect()
    }

    #[test]
    fn add_only_never_removes() {
        // Removed here (c) and removed there (b) since the base: both stay
        // where they still are; only new items travel.
        let m = add_only(
            &keys(&["a", "b", "c"]),
            &keys(&["a", "b", "d"]),
            &keys(&["a", "c", "e"]),
        );
        assert_eq!(m.push, keys(&["d"]));
        assert_eq!(m.pull, keys(&["e"]));
        assert_eq!(m.base, keys(&["a", "b", "d", "c", "e"]));
    }

    #[test]
    fn add_only_unites_on_the_first_run() {
        let m = add_only(&[], &keys(&["a", "b"]), &keys(&["b", "c"]));
        assert_eq!(m.push, keys(&["a"]));
        assert_eq!(m.pull, keys(&["c"]));
    }

    #[test]
    fn add_only_survives_a_cut_list() {
        // One side read only partly (a page lost, songs not matched): the
        // other side keeps everything.
        let all = keys(&["a", "b", "c", "d"]);
        let m = add_only(&all, &all, &keys(&["a"]));
        assert!(m.push.is_empty() && m.pull.is_empty());
        assert_eq!(m.base, all);
        let m = add_only(&all, &keys(&["a"]), &all);
        assert!(m.push.is_empty() && m.pull.is_empty());
    }

    #[test]
    fn add_only_without_duplicates() {
        let m = add_only(&[], &keys(&["a", "a"]), &keys(&["b", "b"]));
        assert_eq!(m.push, keys(&["a"]));
        assert_eq!(m.pull, keys(&["b"]));
        assert_eq!(m.base, keys(&["a", "b"]));
    }

    fn v(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn first_sync_unites_both_sides_remote_first() {
        let m = merge_list(&[], &v("xab"), &v("abc"));
        assert_eq!(m.merged, v("abcx"));
        assert_eq!(m.push_add, v("x"));
        assert!(m.push_remove.is_empty());
        assert!(m.local_changed);
        assert!(!m.remote_reordered);
    }

    #[test]
    fn nothing_changed_means_nothing_to_do() {
        let m = merge_list(&v("abc"), &v("abc"), &v("abc"));
        assert_eq!(m.merged, v("abc"));
        assert!(m.push_add.is_empty() && m.push_remove.is_empty());
        assert!(!m.local_changed && !m.remote_reordered);
    }

    #[test]
    fn local_adds_and_removes_are_pushed() {
        let m = merge_list(&v("abc"), &v("acd"), &v("abc"));
        assert_eq!(m.merged, v("acd"));
        assert_eq!(m.push_add, v("d"));
        assert_eq!(m.push_remove, v("b"));
        assert!(!m.local_changed);
        assert!(!m.remote_reordered);
    }

    #[test]
    fn remote_changes_are_pulled() {
        let m = merge_list(&v("abc"), &v("abc"), &v("zac"));
        assert_eq!(m.merged, v("zac"));
        assert!(m.push_add.is_empty() && m.push_remove.is_empty());
        assert!(m.local_changed);
    }

    #[test]
    fn both_sides_changed() {
        // Local removed b and added x; the phone removed c and added y.
        let m = merge_list(&v("abc"), &v("acx"), &v("aby"));
        assert_eq!(m.merged, v("ayx"));
        assert_eq!(m.push_add, v("x"));
        assert_eq!(m.push_remove, v("b"));
        assert!(m.local_changed);
        assert!(!m.remote_reordered);
    }

    #[test]
    fn a_local_reorder_is_pushed_when_the_remote_kept_its_order() {
        let m = merge_list(&v("abc"), &v("cab"), &v("abc"));
        assert_eq!(m.merged, v("cab"));
        assert!(m.remote_reordered);
        assert!(!m.local_changed);
        // A remote reorder wins over a local one.
        let both = merge_list(&v("abc"), &v("cab"), &v("bca"));
        assert_eq!(both.merged, v("bca"));
        assert!(both.local_changed);
    }

    #[test]
    fn sets_merge_additions_and_removals_from_both_sides() {
        let m = merge_set(&v("abc"), &v("abd"), &v("bce"));
        // a removed remotely, c removed locally, d added locally, e remotely.
        assert_eq!(m.merged, v("bde"));
        assert_eq!(m.push_add, v("d"));
        assert_eq!(m.push_remove, v("c"));
        assert_eq!(m.pull_add, v("e"));
        assert_eq!(m.pull_remove, v("a"));
        let first = merge_set(&[], &v("ab"), &v("bc"));
        assert_eq!(first.merged, v("abc"));
        assert_eq!(first.push_add, v("a"));
        assert_eq!(first.pull_add, v("c"));
    }

    #[test]
    fn texts_keep_the_side_that_changed() {
        assert_eq!(merge_text("Old", "New", "Old"), "New");
        assert_eq!(merge_text("Old", "Old", "Phone"), "Phone");
        assert_eq!(merge_text("Old", "New", "Phone"), "Phone");
    }
}
