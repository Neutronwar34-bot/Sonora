//! Manual check of the WebM → Ogg/Opus remux with a real stream:
//! `cargo run -p sonora-audio --example remux_opus -- <video_id> <out_dir>`
//! Downloads the Opus stream, remuxes it and decodes the `.opus` result.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Read;

use sonora_audio::decode::{Decoder, hint_for};
use sonora_audio::source::HttpRangeSource;

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let id = args.next().unwrap_or_else(|| "0rSFRaxzdkI".into());
    let dir = std::path::PathBuf::from(args.next().expect("output folder"));
    let cfg: serde_json::Value =
        serde_json::from_str(include_str!("../../../resources/innertube-clients.json")).unwrap();
    let http = sonora_common::http::build().unwrap();
    let resolver =
        sonora_resolver::Resolver::new(http, cfg["player"].as_array().unwrap(), None, None);
    let prefs = sonora_resolver::AudioPrefs {
        prefer_opus: true,
        low_bitrate: false,
    };
    let s = resolver.resolve(&id, &prefs).await.unwrap();
    println!("itag {:?} {}", s.itag, s.mime);
    let (url, headers, len) = (s.url, s.headers, s.content_length);
    let webm = dir.join(format!("{id}.webm"));
    let opus = dir.join(format!("{id}.opus"));
    let (w2, o2) = (webm.clone(), opus.clone());
    tokio::task::spawn_blocking(move || {
        let client = reqwest::blocking::Client::new();
        let mut src = HttpRangeSource::open(client, &url, &headers, len).unwrap();
        let mut bytes = Vec::new();
        src.read_to_end(&mut bytes).unwrap();
        std::fs::write(&w2, &bytes).unwrap();
        println!("webm {} KB", bytes.len() / 1024);
        let started = std::time::Instant::now();
        sonora_audio::remux::webm_to_ogg_opus(&w2, &o2).unwrap();
        println!(
            "remuxed in {:?}, opus {} KB",
            started.elapsed(),
            std::fs::metadata(&o2).unwrap().len() / 1024
        );
        let original = Decoder::open(
            Box::new(std::fs::File::open(&w2).unwrap()),
            &hint_for(None, Some("webm")),
        )
        .unwrap();
        let mut dec = Decoder::open(
            Box::new(std::fs::File::open(&o2).unwrap()),
            &hint_for(None, Some("opus")),
        )
        .unwrap();
        let mut out = Vec::new();
        let mut frames = 0usize;
        while let Some(n) = dec.next_block(&mut out).unwrap() {
            frames += n;
            out.clear();
        }
        println!(
            "webm duration {:?}; opus header duration {:?}; decoded {:.2} s at {} Hz x{}",
            original.duration,
            dec.duration,
            frames as f64 / f64::from(dec.rate),
            dec.rate,
            dec.channels
        );
    })
    .await
    .unwrap();
    let _ = std::fs::remove_file(&webm);
}
