//! Parser tests over recorded responses (`node scripts/record-fixtures.mjs`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::Value;
use sonora_common::{AlbumKind, ShelfItem, TrackKind};
use sonora_ytm::search::{parse_search, parse_search_continuation, parse_suggestions};

fn fixture(name: &str) -> Value {
    let path = format!(
        "{}/../../tests/fixtures/ytm/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    serde_json::from_str(&text).unwrap()
}

fn tracks(items: &[ShelfItem]) -> Vec<&sonora_common::Track> {
    items
        .iter()
        .filter_map(|i| match i {
            ShelfItem::Track(t) => Some(t),
            _ => None,
        })
        .collect()
}

#[test]
fn songs_filter_yields_complete_songs() {
    let page = parse_search(&fixture("search_songs"), true);
    let songs = tracks(&page.items);
    assert!(songs.len() >= 15, "only {} songs", songs.len());
    assert_eq!(
        songs.len(),
        page.items.len(),
        "non-track items in songs filter"
    );
    for s in &songs {
        assert_eq!(s.video_id.len(), 11, "{s:?}");
        assert!(!s.title.is_empty());
        assert!(!s.artists.is_empty(), "no artists: {s:?}");
        assert!(s.duration_ms.is_some(), "no duration: {s:?}");
        assert!(s.thumbnail.is_some());
        assert_eq!(s.kind, TrackKind::Song);
    }
    // Most songs belong to an album with an id.
    let with_album = songs
        .iter()
        .filter(|s| s.album.as_ref().is_some_and(|a| a.id.is_some()))
        .count();
    assert!(
        with_album * 2 > songs.len(),
        "{with_album}/{} with album",
        songs.len()
    );
    // Artist names are not polluted by durations or view counts.
    assert!(
        songs
            .iter()
            .flat_map(|s| &s.artists)
            .all(|a| !a.name.contains(':'))
    );
    assert!(page.continuation.is_some());
    assert!(page.top.is_none());
}

#[test]
fn videos_filter_yields_videos() {
    let page = parse_search(&fixture("search_videos"), true);
    let videos = tracks(&page.items);
    assert!(videos.len() >= 10);
    assert!(videos.iter().filter(|v| v.kind == TrackKind::Video).count() * 10 >= videos.len() * 8);
    assert!(
        videos
            .iter()
            .all(|v| !v.artists.is_empty() && v.duration_ms.is_some())
    );
}

#[test]
fn albums_filter_yields_albums() {
    let page = parse_search(&fixture("search_albums"), true);
    assert!(page.items.len() >= 10);
    for item in &page.items {
        let ShelfItem::Album(a) = item else {
            panic!("not an album: {item:?}")
        };
        assert!(a.id.starts_with("MPRE"), "{a:?}");
        assert!(!a.artists.is_empty(), "no artists: {a:?}");
    }
    let kinds: Vec<_> = page
        .items
        .iter()
        .filter_map(|i| match i {
            ShelfItem::Album(a) => a.kind,
            _ => None,
        })
        .collect();
    assert!(kinds.contains(&AlbumKind::Album));
    assert!(
        page.items
            .iter()
            .any(|i| matches!(i, ShelfItem::Album(a) if a.year.is_some()))
    );
}

#[test]
fn artists_filter_yields_artists() {
    let page = parse_search(&fixture("search_artists"), true);
    assert!(!page.items.is_empty());
    for item in &page.items {
        let ShelfItem::Artist(a) = item else {
            panic!("not an artist: {item:?}")
        };
        assert!(a.id.starts_with("UC"), "{a:?}");
        assert!(!a.name.is_empty());
    }
}

#[test]
fn playlist_filters_yield_playlists() {
    for name in ["search_community_playlists", "search_featured_playlists"] {
        let page = parse_search(&fixture(name), true);
        assert!(page.items.len() >= 5, "{name}: {} items", page.items.len());
        for item in &page.items {
            let ShelfItem::Playlist(p) = item else {
                panic!("{name}: not a playlist: {item:?}")
            };
            assert!(!p.id.starts_with("VL"), "{p:?}");
            assert!(!p.title.is_empty());
        }
    }
}

#[test]
fn unfiltered_search_has_top_result_and_mixed_items() {
    let page = parse_search(&fixture("search_all"), false);
    assert!(page.top.is_some(), "no top result");
    assert!(page.items.len() >= 10, "{} items", page.items.len());
    let has = |f: fn(&ShelfItem) -> bool| page.items.iter().any(f);
    assert!(has(|i| matches!(i, ShelfItem::Track(_))));
    assert!(has(|i| matches!(i, ShelfItem::Album(_))));
    // Type labels ("Canción", "Álbum") never leak into artist names.
    for t in tracks(&page.items) {
        assert!(
            t.artists
                .iter()
                .all(|a| a.name != "Canción" && a.name != "Video"),
            "{t:?}"
        );
    }
    assert!(page.continuation.is_none());
    // Songs under the top-result card inherit the card's artist.
    let top = page.top.as_ref().unwrap();
    if let ShelfItem::Track(t) = top {
        assert!(!t.artists.is_empty(), "{t:?}");
    }
    assert!(tracks(&page.items).iter().all(|t| !t.artists.is_empty()));
}

#[test]
fn continuation_page_parses() {
    let page = parse_search_continuation(&fixture("search_songs_continuation"));
    assert!(
        tracks(&page.items).len() >= 10,
        "{} items",
        page.items.len()
    );
    assert!(page.continuation.is_some());
}

#[test]
fn nonsense_query_has_no_results() {
    let page = parse_search(&fixture("search_empty"), true);
    assert!(page.items.len() <= 20);
    assert!(page.top.is_none());
}

#[test]
fn suggestions_parse() {
    let s = parse_suggestions(&fixture("suggestions"));
    assert!(s.queries.len() >= 3);
    assert!(
        s.queries.iter().all(|q| q.starts_with("bad bu")),
        "{:?}",
        s.queries
    );
    assert!(!s.items.is_empty());
}

/// Smoke test against the real API: `cargo test -p sonora-ytm -- --ignored`.
#[tokio::test]
#[ignore = "needs network"]
async fn live_search_returns_coherent_results() {
    let cfg = sonora_ytm::config::ClientsFile::bundled().unwrap().music;
    let http = sonora_common::http::build().unwrap();
    let ytm = sonora_ytm::Ytm::new(
        sonora_ytm::InnertubeClient::new(http, cfg, sonora_ytm::Locale::default()),
        None,
    );
    let page = ytm
        .search("daft punk", Some(sonora_ytm::SearchFilter::Songs), None)
        .await
        .unwrap();
    let songs = tracks(&page.items);
    assert!(songs.len() >= 10);
    assert!(songs.iter().any(|s| {
        s.artists
            .iter()
            .any(|a| a.name.to_lowercase().contains("daft punk"))
    }));
    let next = ytm
        .search(
            "daft punk",
            Some(sonora_ytm::SearchFilter::Songs),
            page.continuation.as_deref(),
        )
        .await
        .unwrap();
    assert!(!next.items.is_empty());
    let all = ytm.search("daft punk", None, None).await.unwrap();
    assert!(all.top.is_some());
    let sugg = ytm.suggestions("daft pu").await.unwrap();
    assert!(!sugg.queries.is_empty());
    assert!(ytm.client().visitor_id().is_some());
}
