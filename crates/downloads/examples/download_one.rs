//! Manual end-to-end check: resolve, download by ranges, tag with a cover and
//! read the tags back. `cargo run -p sonora-downloads --example download_one -- <video_id> <out_dir>`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::AtomicBool;
use std::time::Instant;

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::Accessor;
use sonora_downloads::fetch;
use sonora_downloads::paths::{Placement, destination};
use sonora_downloads::tag::{TagInfo, write_tags};

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let id = args.next().unwrap_or_else(|| "0rSFRaxzdkI".into());
    let out = std::path::PathBuf::from(args.next().expect("output dir"));

    let cfg: serde_json::Value =
        serde_json::from_str(include_str!("../../../resources/innertube-clients.json")).unwrap();
    let http = sonora_common::http::build().unwrap();
    let resolver =
        sonora_resolver::Resolver::new(http.clone(), cfg["player"].as_array().unwrap(), None, None);
    let stream = resolver.resolve(&id, &Default::default()).await.unwrap();
    println!(
        "resolved: {:?} {} bytes",
        stream.codec,
        stream.content_length.unwrap_or(0)
    );

    std::fs::create_dir_all(&out).unwrap();
    let part = out.join(format!("{id}.m4a.part"));
    let t0 = Instant::now();
    let size = fetch::download(
        &reqwest::Client::new(),
        &stream,
        &part,
        &AtomicBool::new(false),
        &mut |_, _| {},
    )
    .await
    .unwrap();
    println!("downloaded {size} bytes in {:?}", t0.elapsed());

    let cover = http
        .get(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap()
        .to_vec();
    let info = TagInfo {
        title: "Prueba Título".into(),
        artists: vec!["Artista Uno".into(), "Artista Dos".into()],
        album_artist: Some("Artista Uno".into()),
        album: Some("Álbum de prueba".into()),
        track_no: Some(3),
        year: Some(2024),
        cover: Some(cover),
    };
    write_tags(&part, &info).unwrap();
    let dest = destination(
        &out,
        &Placement {
            title: &info.title,
            artist: "Artista Uno",
            album: info.album.as_deref(),
            track_no: Some(3),
            ext: "m4a",
        },
    );
    std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
    std::fs::rename(&part, &dest).unwrap();

    let file = lofty::read_from_path(&dest).unwrap();
    let tag = file.primary_tag().unwrap();
    println!("file: {}", dest.display());
    println!(
        "title={:?} artist={:?} album={:?} track={:?} pictures={} duration={:?}",
        tag.title(),
        tag.artist(),
        tag.album(),
        tag.track(),
        tag.pictures().len(),
        file.properties().duration()
    );
}
