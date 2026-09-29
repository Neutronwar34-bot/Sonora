//! Playback stability under CPU load, without sound (null output):
//! `cargo run --release -p sonora-audio --example stability -- <aac|opus> <seconds>`
//!
//! Streams a real track through the engine while three threads keep the CPU
//! busy, then reports dropouts, how fast pause silences the output and how
//! long "next" takes to play. The acceptance bar: 0 underruns, pause < 50 ms,
//! next < 1.5 s.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use sonora_audio::{
    AudioEngine, EngineConfig, EngineEvent, OutputTarget, PlayableItem, PlaybackState, Source,
};
use sonora_common::stream::ResolvedStream;
use sonora_resolver::AudioPrefs;

fn item(id: &str, s: &ResolvedStream) -> PlayableItem {
    PlayableItem {
        id: id.into(),
        source: Source::Http {
            url: s.url.clone(),
            headers: s.headers.clone(),
            content_length: s.content_length,
            mime: Some(s.mime.clone()),
        },
        gain_db: 0.0,
        duration_hint: s.duration_ms.map(Duration::from_millis),
    }
}

fn wait_for(rx: &Receiver<EngineEvent>, state: PlaybackState) -> Duration {
    let t = Instant::now();
    loop {
        match rx
            .recv_timeout(Duration::from_secs(30))
            .expect("engine answered")
        {
            EngineEvent::StateChanged(s) if s == state => return t.elapsed(),
            EngineEvent::Error { message, .. } => panic!("{message}"),
            _ => {}
        }
    }
}

#[tokio::main]
async fn main() {
    let format = std::env::args().nth(1).unwrap_or_else(|| "aac".into());
    let seconds: u64 = std::env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .unwrap_or(30);
    let prefs = AudioPrefs {
        prefer_opus: format == "opus",
        low_bitrate: false,
    };
    let ids = ["D6YZ3a-m0HE", "J-7knuczw2E"];
    let cfg: serde_json::Value =
        serde_json::from_str(include_str!("../../../resources/innertube-clients.json")).unwrap();
    let http = sonora_common::http::build().unwrap();
    let resolver =
        sonora_resolver::Resolver::new(http.clone(), cfg["player"].as_array().unwrap(), None, None);
    let mut streams = Vec::new();
    for id in ids {
        streams.push(resolver.resolve(id, &prefs).await.unwrap());
    }
    println!("format: {} ({})", streams[0].mime, format);
    if std::env::var_os("STABILITY_PROBE").is_some() {
        let s = &streams[0];
        let mut req = http.get(&s.url).header("Range", "bytes=0-15");
        for (k, v) in &s.headers {
            req = req.header(k, v);
        }
        let res = req.send().await.unwrap();
        let status = res.status();
        let body = res.bytes().await.unwrap();
        println!(
            "probe fetch: HTTP {status}, first bytes {:02x?}",
            &body[..body.len().min(16)]
        );
    }

    // Keep three cores busy, like an IDE, a browser and a game in the background.
    let stop = Arc::new(AtomicBool::new(false));
    for _ in 0..3 {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut x = 0u64;
            while !stop.load(Ordering::Relaxed) {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
            }
            std::hint::black_box(x);
        });
    }

    let (engine, rx) = AudioEngine::new(EngineConfig {
        output: OutputTarget::Null {
            rate: 48_000,
            channels: 2,
        },
        volume: 1.0,
        cache: None,
    })
    .unwrap();

    engine.load(item(ids[0], &streams[0]), Duration::ZERO, true);
    let start = wait_for(&rx, PlaybackState::Playing);
    let before = engine.underruns();
    std::thread::sleep(Duration::from_secs(seconds));
    let dropouts = engine.underruns() - before;

    // Pause: the output must stop consuming at once.
    let t = Instant::now();
    engine.pause();
    let paused = wait_for(&rx, PlaybackState::Paused);
    let pause_ack = t.elapsed();
    let _ = paused;
    engine.play();
    wait_for(&rx, PlaybackState::Playing);

    // Next: a different track from the network, no prefetched head.
    let t = Instant::now();
    engine.load(item(ids[1], &streams[1]), Duration::ZERO, true);
    wait_for(&rx, PlaybackState::Playing);
    let next = t.elapsed();
    std::thread::sleep(Duration::from_secs(3));
    let dropouts_after = engine.underruns() - before - dropouts;
    stop.store(true, Ordering::Relaxed);

    println!("start: {start:?}");
    println!("underruns in {seconds} s under load: {dropouts}");
    println!("pause acknowledged by the engine after: {pause_ack:?}");
    println!("next track playing after: {next:?}");
    println!("underruns after next: {dropouts_after}");
}
