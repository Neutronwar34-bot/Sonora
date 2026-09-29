//! Measures "next" → playing with and without a prefetched head (T1.5 acceptance):
//! `cargo run -p sonora-audio --example next_latency`
//! Plays at an inaudible volume on the real device.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use sonora_audio::{
    AudioEngine, EngineConfig, EngineEvent, PlayableItem, PlaybackState, Source, SourceCache,
};
use sonora_cache::AudioCache;
use sonora_common::stream::ResolvedStream;

struct Adapter(Arc<AudioCache>);

impl SourceCache for Adapter {
    fn head(&self, id: &str, ext: &str, total: Option<u64>) -> Option<Vec<u8>> {
        self.0.head_as(id, ext, total)
    }
    fn store_complete(&self, id: &str, ext: &str, bytes: Vec<u8>) {
        let _ = self.0.store_complete(id, ext, &bytes);
    }
}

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

fn time_to_playing(engine: &AudioEngine, rx: &Receiver<EngineEvent>, it: PlayableItem) -> Duration {
    while rx.try_recv().is_ok() {}
    let t = Instant::now();
    engine.load(it, Duration::ZERO, true);
    loop {
        match rx.recv_timeout(Duration::from_secs(20)).unwrap() {
            EngineEvent::StateChanged(PlaybackState::Playing) => return t.elapsed(),
            EngineEvent::Error { message, .. } => panic!("{message}"),
            _ => {}
        }
    }
}

#[tokio::main]
async fn main() {
    let ids = ["0rSFRaxzdkI", "J-7knuczw2E", "JseJETvMtHY"];
    let cfg: serde_json::Value =
        serde_json::from_str(include_str!("../../../resources/innertube-clients.json")).unwrap();
    let http = sonora_common::http::build().unwrap();
    let resolver =
        sonora_resolver::Resolver::new(http.clone(), cfg["player"].as_array().unwrap(), None, None);
    let mut streams = Vec::new();
    for id in ids {
        streams.push(resolver.resolve(id, &Default::default()).await.unwrap());
    }

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/audio-cache");
    let _ = std::fs::remove_dir_all(&dir);
    let cache = Arc::new(AudioCache::open(&dir, None).unwrap());

    // Prefetch the head of track 2 like the player does for the next tracks.
    let s = &streams[1];
    let mut req = http.get(&s.url).header(
        "Range",
        format!("bytes=0-{}", sonora_cache::audio::HEAD_BYTES - 1),
    );
    for (k, v) in &s.headers {
        req = req.header(k, v);
    }
    let head = req.send().await.unwrap().bytes().await.unwrap();
    cache
        .store_head(ids[1], "m4a", &head, s.content_length)
        .unwrap();

    // Stage timings without the engine: seeded source → decoder → first block.
    let (url, headers, len, mime, seed) = (
        s.url.clone(),
        s.headers.clone(),
        s.content_length,
        s.mime.clone(),
        cache.head(ids[1]),
    );
    std::thread::spawn(move || {
        let client = reqwest::blocking::Client::new();
        let t = Instant::now();
        let src = sonora_audio::source::HttpRangeSource::open_seeded(
            client, &url, &headers, len, seed, None,
        )
        .unwrap();
        let t_open = t.elapsed();
        let hint = sonora_audio::decode::hint_for(Some(&mime), None);
        let mut dec = sonora_audio::decode::Decoder::open(Box::new(src), &hint).unwrap();
        let t_probe = t.elapsed();
        let mut out = Vec::new();
        dec.next_block(&mut out).unwrap();
        println!(
            "stages: open {t_open:?}, probe {t_probe:?}, first block {:?}",
            t.elapsed()
        );
    })
    .join()
    .unwrap();

    let (engine, rx) = AudioEngine::new(EngineConfig {
        volume: 0.02,
        cache: Some(Arc::new(Adapter(cache.clone()))),
        ..Default::default()
    })
    .unwrap();

    let first = time_to_playing(&engine, &rx, item(ids[0], &streams[0]));
    std::thread::sleep(Duration::from_secs(2));
    let prefetched = time_to_playing(&engine, &rx, item(ids[1], &streams[1]));
    std::thread::sleep(Duration::from_secs(2));
    let cold = time_to_playing(&engine, &rx, item(ids[2], &streams[2]));
    std::thread::sleep(Duration::from_secs(1));

    println!("first track (device open, no head): {first:?}");
    println!("next with prefetched head:          {prefetched:?}");
    println!("next without head (URL only):       {cold:?}");
    assert!(prefetched < Duration::from_millis(100), "budget: < 100 ms");
    println!("OK");
}
