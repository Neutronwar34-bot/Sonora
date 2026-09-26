//! Parser tests for artist, album, playlist and watch pages over recorded
//! responses (`node scripts/record-fixtures.mjs`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::Value;
use sonora_common::{AlbumKind, ShelfItem, TrackKind};
use sonora_ytm::browse::{
    parse_album, parse_artist, parse_discography, parse_home, parse_home_continuation,
    parse_library_playlists, parse_mood_categories, parse_playlist, parse_playlist_continuation,
};
use sonora_ytm::watch::{parse_lyrics, parse_watch};

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/../../tests/fixtures/ytm/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).unwrap()
}

#[test]
fn home_shelves_and_continuation() {
    let home = parse_home(&fixture("home"));
    assert!(!home.shelves.is_empty());
    assert!(home.continuation.is_some());
    let first = &home.shelves[0];
    assert!(!first.title.is_empty());
    assert!(first.strapline.is_some());
    assert!(first.items.len() >= 5, "{}", first.items.len());
    let more = parse_home_continuation(&fixture("home_continuation"));
    assert!(more.shelves.len() >= 2);
    assert!(more.continuation.is_some());
    // Every shelf item is something we can open or play.
    for s in home.shelves.iter().chain(&more.shelves) {
        for item in &s.items {
            match item {
                ShelfItem::Track(t) => assert_eq!(t.video_id.len(), 11),
                ShelfItem::Album(a) => assert!(!a.id.is_empty()),
                ShelfItem::Artist(a) => assert!(!a.id.is_empty()),
                ShelfItem::Playlist(p) => assert!(!p.id.is_empty()),
            }
        }
    }
}

#[test]
fn explore_pages() {
    let charts = parse_home(&fixture("explore_charts"));
    assert!(charts.shelves.len() >= 2, "{}", charts.shelves.len());
    assert!(
        charts
            .shelves
            .iter()
            .any(|s| s.items.iter().any(|i| matches!(i, ShelfItem::Artist(_))))
    );
    let releases = parse_home(&fixture("explore_new_releases"));
    assert!(releases.shelves.len() >= 2);
    assert!(
        releases.shelves[0]
            .items
            .iter()
            .all(|i| matches!(i, ShelfItem::Album(_)))
    );
    let moods = parse_mood_categories(&fixture("explore_moods"));
    assert_eq!(moods.len(), 2);
    assert!(moods[1].categories.len() > 20);
    let c = &moods[0].categories[0];
    assert!(!c.title.is_empty() && !c.params.is_empty());
    assert!(
        c.color
            .as_deref()
            .is_some_and(|x| x.len() == 7 && x.starts_with('#'))
    );
    let mood = parse_home(&fixture("explore_mood_playlists"));
    assert!(mood.shelves.len() > 5);
    assert!(
        mood.shelves[0]
            .items
            .iter()
            .all(|i| matches!(i, ShelfItem::Playlist(_)))
    );
}

/// First `key` object found depth-first.
fn first<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m
            .get(key)
            .or_else(|| m.values().find_map(|x| first(x, key))),
        Value::Array(a) => a.iter().find_map(|x| first(x, key)),
        _ => None,
    }
}

#[test]
fn library_playlist_grid_skips_liked_music() {
    // No signed-in fixture: build the grid from real playlist items.
    let item = first(
        &fixture("explore_mood_playlists"),
        "musicTwoRowItemRenderer",
    )
    .unwrap()
    .clone();
    let mut liked = item.clone();
    let text = serde_json::to_string(&liked).unwrap();
    let id = first(&item, "browseId")
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    liked = serde_json::from_str(&text.replace(&id, "VLLM")).unwrap();
    let json = serde_json::json!({ "contents": { "gridRenderer": { "items": [
        { "musicTwoRowItemRenderer": liked },
        { "musicTwoRowItemRenderer": item },
    ] } } });
    let lists = parse_library_playlists(&json);
    assert_eq!(lists.len(), 1);
    assert_eq!(format!("VL{}", lists[0].id), id);
    assert!(parse_library_playlists(&serde_json::json!({})).is_empty());
}

#[test]
fn lyrics_tab() {
    let l = parse_lyrics(&fixture("lyrics")).unwrap();
    assert!(l.text.starts_with("Yeh, yeh"), "{}", &l.text[..40]);
    assert!(!l.text.contains('\r'));
    assert!(l.text.lines().count() > 40);
    assert!(l.source.as_deref().is_some_and(|s| s.contains("LyricFind")));
    assert_eq!(parse_lyrics(&serde_json::json!({})), None);
}

#[test]
fn artist_page() {
    let a = parse_artist(&fixture("artist"), "UCiY3z8HAGD6BlSNKVn2kSvQ");
    assert_eq!(a.name, "Bad Bunny");
    assert!(
        a.subscribers
            .as_deref()
            .is_some_and(|s| s.starts_with(char::is_numeric))
    );
    assert!(a.description.is_some());
    assert!(a.thumbnail.is_some());

    assert_eq!(a.top_tracks.len(), 5);
    for t in &a.top_tracks {
        assert_eq!(t.video_id.len(), 11);
        assert!(!t.artists.is_empty(), "{t:?}");
    }
    assert!(
        a.songs_playlist_id
            .as_deref()
            .is_some_and(|p| !p.starts_with("VL"))
    );

    assert!(!a.albums.is_empty());
    assert!(
        a.albums
            .iter()
            .all(|x| x.id.starts_with("MPRE") && x.year.is_some())
    );
    assert!(!a.singles.is_empty());
    assert!(
        a.singles
            .iter()
            .all(|x| matches!(x.kind, Some(AlbumKind::Single | AlbumKind::Ep)))
    );
    let link = a.singles_link.as_ref().expect("singles link");
    assert!(link.browse_id.starts_with("MPAD") && link.params.is_some());

    assert!(!a.videos.is_empty());
    assert!(a.videos.iter().all(|v| v.video_id.len() == 11));
    assert!(!a.playlists.is_empty());
    assert!(a.related.len() >= 5);
    assert!(a.related.iter().all(|r| r.id.starts_with("UC")));

    let radio = a.radio.as_ref().expect("radio seed");
    assert!(radio.playlist_id.is_some());
    assert!(a.shuffle.as_ref().is_some_and(|s| s.playlist_id.is_some()));
}

#[test]
fn discography_grid() {
    let albums = parse_discography(&fixture("artist_albums"));
    assert!(albums.len() > 20, "only {}", albums.len());
    assert!(
        albums
            .iter()
            .all(|a| a.id.starts_with("MPRE") && !a.title.is_empty())
    );
    assert!(albums.iter().all(|a| a.thumbnail.is_some()));
}

#[test]
fn album_page() {
    let a = parse_album(&fixture("album"), "MPREb_tZC7e1H5mfm");
    assert_eq!(a.title, "DeBÍ TiRAR MáS FOToS");
    assert_eq!(a.kind, Some(AlbumKind::Album));
    assert_eq!(a.year, Some(2025));
    assert_eq!(
        a.artists.first().map(|x| x.name.as_str()),
        Some("Bad Bunny")
    );
    assert!(a.artists[0].id.is_some());
    assert!(
        a.playlist_id
            .as_deref()
            .is_some_and(|p| p.starts_with("OLAK"))
    );
    assert!(a.thumbnail.is_some());
    assert!(a.description.is_some());

    assert_eq!(a.tracks.len(), 17);
    assert_eq!(a.tracks[0].title, "NUEVAYoL");
    for t in &a.tracks {
        assert_eq!(
            t.album.as_ref().and_then(|x| x.id.as_deref()),
            Some("MPREb_tZC7e1H5mfm")
        );
        assert!(t.duration_ms.is_some(), "{t:?}");
        assert!(!t.artists.is_empty());
        assert!(t.thumbnail.is_some());
        // Play counts are not mistaken for artists.
        assert!(
            t.artists
                .iter()
                .all(|x| !x.name.starts_with(char::is_numeric))
        );
    }
    let total: u64 = a.tracks.iter().filter_map(|t| t.duration_ms).sum();
    assert_eq!(a.duration_ms, Some(total));
    assert!(total > 55 * 60_000);
}

#[test]
fn playlist_pages() {
    let p = parse_playlist(
        &fixture("playlist"),
        "RDCLAK5uy_mfut9V_o1n9nVG_m5yZ3ztCif29AHUffI",
    );
    assert_eq!(p.title, "Rock relajado");
    assert_eq!(p.total, Some(166));
    assert_eq!(
        p.author.as_ref().map(|a| a.name.as_str()),
        Some("YouTube Music")
    );
    assert!(p.description.is_some());
    assert!(p.thumbnail.is_some());
    assert_eq!(p.tracks.len(), 100);
    assert!(
        p.tracks
            .iter()
            .all(|t| t.duration_ms.is_some() && !t.artists.is_empty())
    );
    assert!(p.continuation.is_some());

    let next = parse_playlist_continuation(&fixture("playlist_continuation"));
    assert!(!next.tracks.is_empty());
    let first: std::collections::HashSet<_> = p.tracks.iter().map(|t| &t.video_id).collect();
    assert!(next.tracks.iter().all(|t| !first.contains(&t.video_id)));
    // The second page completes the playlist.
    assert_eq!(p.tracks.len() + next.tracks.len(), 166);
    assert!(next.continuation.is_none());
}

#[test]
fn radio_watch_playlist() {
    let w = parse_watch(&fixture("watch_radio"));
    assert!(w.tracks.len() >= 25, "only {}", w.tracks.len());
    assert_eq!(w.tracks[0].video_id, "0rSFRaxzdkI");
    assert_eq!(w.playlist_id.as_deref(), Some("RDAMVM0rSFRaxzdkI"));
    assert!(w.continuation.is_some());
    assert!(
        w.lyrics_id
            .as_deref()
            .is_some_and(|l| l.starts_with("MPLY"))
    );
    assert!(w.related_id.is_some());
    let t = &w.tracks[1];
    assert_eq!(t.title, "Si Estuviésemos Juntos Juntos");
    assert_eq!(t.artists[0].name, "Bad Bunny");
    assert_eq!(t.album.as_ref().map(|a| a.title.as_str()), Some("X 100PRE"));
    assert_eq!(t.duration_ms, Some(170_000));
    assert_eq!(t.year, Some(2018));
    assert_eq!(t.kind, TrackKind::Song);
    assert!(t.thumbnail.is_some());
}
