//! Seeds a test library for performance runs (T1.14):
//! `cargo run --release -p sonora-library --example seed -- <db> [tracks] [theme]`
//!
//! Inserts `tracks` synthetic tracks (default 10 000), likes a third of them,
//! creates 12 playlists (the largest with 2 000 items), a play history, saves a
//! few albums and artists, and sets the theme. Existing seed data is replaced;
//! the rest of the database is kept.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use sonora_common::settings::Settings;
use sonora_common::{
    AlbumKind, AlbumRef, AlbumSummary, ArtistRef, ArtistSummary, Thumb, Track, TrackKind,
};
use sonora_library::tracks::{Play, record_play, upsert_tracks};
use sonora_library::{Database, collection, playlists, settings};

const WORDS: [&str; 16] = [
    "amor", "noche", "fuego", "luna", "cielo", "sol", "mar", "vida", "sueño", "corazón", "tiempo",
    "ciudad", "lluvia", "baile", "camino", "estrella",
];

fn track(i: usize) -> Track {
    let w = |k: usize| WORDS[(i / k) % WORDS.len()];
    let artist = i % 500;
    let album = i % 1200;
    Track {
        video_id: format!("seed{i:07}"),
        title: format!("{} {} {}", w(1), w(3), w(7)),
        artists: vec![ArtistRef {
            id: Some(format!("UCseed{artist:04}")),
            name: format!("Artista {} {artist}", w(5)),
        }],
        album: Some(AlbumRef {
            id: Some(format!("MPREseed{album:05}")),
            title: format!("Álbum {} {album}", w(11)),
        }),
        duration_ms: Some(120_000 + (i as u64 * 7919) % 240_000),
        // No real image: the UI falls back gracefully and nothing hits the network.
        thumbnail: None::<Thumb>,
        explicit: i.is_multiple_of(13),
        kind: TrackKind::Song,
        year: Some(1980 + (i % 45) as u16),
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let db_path = std::path::PathBuf::from(args.next().expect("usage: seed <db> [tracks] [theme]"));
    let count: usize = args.next().and_then(|n| n.parse().ok()).unwrap_or(10_000);
    let theme = args.next();
    if let Some(dir) = db_path.parent() {
        std::fs::create_dir_all(dir).unwrap();
    }
    let started = std::time::Instant::now();
    let db = Database::open(&db_path).unwrap();
    let all: Vec<Track> = (0..count).map(track).collect();

    db.write_blocking(move |c| {
        // Replace earlier seed data (playlists are recognized by name).
        c.execute("DELETE FROM playlists WHERE name LIKE 'Seed %'", [])?;
        for chunk in all.chunks(1000) {
            upsert_tracks(c, chunk)?;
        }
        c.execute(
            "UPDATE tracks SET liked_at = 1700000000 + rowid WHERE id LIKE 'seed%' AND rowid % 3 = 0",
            [],
        )?;
        for p in 0..12usize {
            let id = playlists::create(c, &format!("Seed {:02}", p + 1), None)?;
            let size = if p == 0 { 2000 } else { 25 + p * 40 };
            let start = (p * 731) % count.max(1);
            let items: Vec<Track> = (0..size).map(|k| all[(start + k) % count].clone()).collect();
            for chunk in items.chunks(500) {
                playlists::add_items(c, &id, chunk, None)?;
            }
        }
        for i in 0..300usize {
            record_play(
                c,
                &Play {
                    track: all[(i * 37) % count].clone(),
                    played_ms: 180_000,
                    skipped: false,
                    context: None,
                    played_at: 1_790_000_000 + i as i64 * 200,
                },
            )?;
        }
        for a in 0..40usize {
            collection::set_album_saved(
                c,
                &AlbumSummary {
                    id: format!("MPREseed{a:05}"),
                    title: format!("Álbum guardado {a}"),
                    artists: vec![ArtistRef {
                        id: None,
                        name: format!("Artista {a}"),
                    }],
                    year: Some(2000 + (a % 25) as u16),
                    kind: Some(AlbumKind::Album),
                    thumbnail: None,
                },
                None,
                true,
            )?;
            collection::set_artist_followed(
                c,
                &ArtistSummary {
                    id: format!("UCseed{a:04}"),
                    name: format!("Artista seguido {a}"),
                    subscribers: None,
                    thumbnail: None,
                },
                true,
            )?;
        }
        if let Some(theme) = theme {
            let mut s: Settings = settings::load(c)?;
            s.appearance.theme = theme;
            settings::save(c, &s, &["appearance"])?;
        }
        Ok(())
    })
    .unwrap();
    println!(
        "seeded {count} tracks, 12 playlists, 300 plays in {:?}",
        started.elapsed()
    );
}
