//! Library budgets (docs/specs/library.md): with 10 000 tracks, FTS < 10 ms,
//! a 100-row range < 5 ms and moving a playlist item < 1 ms.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use sonora_common::{AlbumRef, ArtistRef, Track, TrackKind};
use sonora_library::query::{TrackFilter, TrackSort, TrackSortKey, tracks_count, tracks_range};
use sonora_library::search::search_local;
use sonora_library::{Database, playlists, tracks};

const WORDS: [&str; 16] = [
    "amor", "noche", "fuego", "luna", "cielo", "sol", "mar", "vida", "sueño", "corazón", "tiempo",
    "ciudad", "lluvia", "baile", "camino", "estrella",
];

fn track(i: usize) -> Track {
    let w = |k: usize| WORDS[(i / k) % WORDS.len()];
    Track {
        video_id: format!("vid{i:08}"),
        title: format!("{} {} {}", w(1), w(3), w(7)),
        artists: vec![ArtistRef {
            id: Some(format!("UC{:04}", i % 500)),
            name: format!("Artista {} {}", w(5), i % 500),
        }],
        album: Some(AlbumRef {
            id: Some(format!("MPRE{:05}", i % 1200)),
            title: format!("Álbum {} {}", w(11), i % 1200),
        }),
        duration_ms: Some(120_000 + (i as u64 * 7919) % 240_000),
        thumbnail: None,
        explicit: i.is_multiple_of(13),
        kind: TrackKind::Song,
        year: Some(1980 + (i % 45) as u16),
    }
}

fn seeded() -> (tempfile::TempDir, Database, String) {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(&dir.path().join("sonora.db")).unwrap();
    let all: Vec<Track> = (0..10_000).map(track).collect();
    let pl = db
        .write_blocking(move |c| {
            tracks::upsert_tracks(c, &all)?;
            let pl = playlists::create(c, "Bench", None)?;
            playlists::add_items(c, &pl, &all[..2_000], None)?;
            c.execute("UPDATE tracks SET liked_at = rowid WHERE rowid % 3 = 0", [])?;
            Ok(pl)
        })
        .unwrap();
    (dir, db, pl)
}

fn benches(c: &mut Criterion) {
    let (_dir, db, pl) = seeded();

    c.bench_function("fts_search_10k", |b| {
        b.iter(|| {
            db.read(|c| search_local(c, black_box("luna cie"), 50))
                .unwrap()
        });
    });

    let by_artist = TrackSort {
        key: TrackSortKey::Artist,
        descending: false,
    };
    c.bench_function("range_100_sorted_by_artist", |b| {
        b.iter(|| {
            db.read(|c| tracks_range(c, &TrackFilter::default(), by_artist, black_box(5_000), 100))
                .unwrap()
        });
    });
    let liked = TrackFilter {
        liked: true,
        ..Default::default()
    };
    c.bench_function("range_100_liked_by_date", |b| {
        b.iter(|| {
            db.read(|c| tracks_range(c, &liked, TrackSort::default(), black_box(1_000), 100))
                .unwrap()
        });
    });
    c.bench_function("count_liked", |b| {
        b.iter(|| db.read(|c| tracks_count(c, black_box(&liked))).unwrap());
    });

    let mut items = db
        .read(|c| playlists::items_range(c, &pl, 0, 1_000))
        .unwrap();
    items.extend(
        db.read(|c| playlists::items_range(c, &pl, 1_000, 1_000))
            .unwrap(),
    );
    let ids: Vec<i64> = items.iter().map(|i| i.item_id).collect();
    let mut k = 0usize;
    c.bench_function("move_playlist_item", |b| {
        b.iter(|| {
            // Move a different item each time between two far-away neighbours.
            k = (k + 37) % 1_000;
            let (item, prev, next) = (ids[k], ids[1_500 + k % 400], ids[1_501 + k % 400]);
            let pl = pl.clone();
            db.write_blocking(move |c| playlists::move_item(c, &pl, item, Some(prev), Some(next)))
                .unwrap();
        });
    });
}

criterion_group!(library, benches);
criterion_main!(library);
