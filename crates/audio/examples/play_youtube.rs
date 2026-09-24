//! Manual acceptance check on the real output device:
//! `cargo run -p sonora-audio --example play_youtube -- <videoId> [volume]`
//! Streams the track over HTTP ranges, seeks, pauses/resumes, then downloads it
//! to a temporary M4A and plays that file. Volume defaults to 0.02 (inaudible).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Write;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use sonora_audio::{AudioEngine, EngineConfig, EngineEvent, PlayableItem, Source};

fn watch(rx: &Receiver<EngineEvent>, secs: f32, label: &str) -> Option<u64> {
    let until = Instant::now() + Duration::from_secs_f32(secs);
    let mut last = None;
    while let Ok(e) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
        match &e {
            EngineEvent::Position { pos_ms, dur_ms } => {
                last = Some(*pos_ms);
                print!("\r[{label}] {pos_ms} / {dur_ms} ms   ");
                let _ = std::io::stdout().flush();
            }
            other => println!("\n[{label}] {other:?}"),
        }
    }
    println!();
    last
}

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let id = args.next().unwrap_or_else(|| "0rSFRaxzdkI".into());
    let volume: f32 = args.next().and_then(|v| v.parse().ok()).unwrap_or(0.02);

    let cfg: serde_json::Value =
        serde_json::from_str(include_str!("../../../resources/innertube-clients.json")).unwrap();
    let http = sonora_common::http::build().unwrap();
    let resolver =
        sonora_resolver::Resolver::new(http.clone(), cfg["player"].as_array().unwrap(), None, None);
    let t0 = Instant::now();
    let s = resolver.resolve(&id, &Default::default()).await.unwrap();
    println!(
        "resolved {id} via {:?} in {:?} ({} bytes, {})",
        s.via,
        t0.elapsed(),
        s.content_length.unwrap_or(0),
        s.mime
    );

    let (engine, rx) = AudioEngine::new(EngineConfig {
        volume,
        ..Default::default()
    })
    .unwrap();
    let item = PlayableItem {
        id: id.clone(),
        source: Source::Http {
            url: s.url.clone(),
            headers: s.headers.clone(),
            content_length: s.content_length,
            mime: Some(s.mime.clone()),
        },
        gain_db: 0.0,
        duration_hint: s.duration_ms.map(Duration::from_millis),
    };
    let clicked = Instant::now();
    engine.load(item, Duration::ZERO, true);
    // Time to first "Playing" (click → sound).
    loop {
        match rx.recv_timeout(Duration::from_secs(20)).unwrap() {
            EngineEvent::StateChanged(sonora_audio::PlaybackState::Playing) => {
                println!("click → playing (stream): {:?}", clicked.elapsed());
                break;
            }
            EngineEvent::Error { message, .. } => panic!("{message}"),
            _ => {}
        }
    }
    let p1 = watch(&rx, 4.0, "stream").unwrap();
    assert!(p1 >= 3_000, "position advanced to {p1}");

    engine.seek(Duration::from_secs(60));
    let p2 = watch(&rx, 2.0, "seek 60s").unwrap();
    assert!((60_000..=62_500).contains(&p2), "after seek {p2}");

    engine.pause();
    let paused_at = watch(&rx, 1.0, "paused");
    std::thread::sleep(Duration::from_millis(800));
    engine.play();
    let p3 = watch(&rx, 1.5, "resumed").unwrap();
    println!("paused at {paused_at:?}, resumed to {p3}");

    // Download the whole file with ranges and play it from disk.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{id}.m4a"));
    let len = s.content_length.unwrap();
    let mut data = Vec::with_capacity(len as usize);
    let mut start = 0u64;
    while start < len {
        let end = (start + 10 * 1024 * 1024).min(len) - 1;
        let mut req = http
            .get(&s.url)
            .header("Range", format!("bytes={start}-{end}"));
        for (k, v) in &s.headers {
            req = req.header(k, v);
        }
        data.extend_from_slice(&req.send().await.unwrap().bytes().await.unwrap());
        start = end + 1;
    }
    std::fs::write(&path, &data).unwrap();
    println!("downloaded {} bytes to {}", data.len(), path.display());

    let clicked = Instant::now();
    engine.load(
        PlayableItem {
            id: format!("{id}-file"),
            source: Source::File(path),
            gain_db: 0.0,
            duration_hint: None,
        },
        Duration::from_secs(30),
        true,
    );
    loop {
        if let EngineEvent::StateChanged(sonora_audio::PlaybackState::Playing) =
            rx.recv_timeout(Duration::from_secs(10)).unwrap()
        {
            println!("click → playing (file): {:?}", clicked.elapsed());
            break;
        }
    }
    let p4 = watch(&rx, 3.0, "file").unwrap();
    assert!((32_000..=34_000).contains(&p4), "file position {p4}");
    println!("underruns: {}", engine.underruns());
    println!("OK");
}
