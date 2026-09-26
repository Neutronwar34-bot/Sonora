//! Manual check of Opus (itag 251, WebM) decoding with a real stream:
//! `cargo run -p sonora-audio --example decode_opus -- <video_id>`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use sonora_audio::decode::{Decoder, hint_for};
use sonora_audio::source::HttpRangeSource;

#[tokio::main]
async fn main() {
    let id = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "0rSFRaxzdkI".into());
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
    println!("itag {:?} {} {:?}", s.itag, s.mime, s.codec);

    let (url, headers, len, mime) = (s.url, s.headers, s.content_length, s.mime);
    let result = tokio::task::spawn_blocking(move || {
        let client = reqwest::blocking::Client::new();
        let src = HttpRangeSource::open(client, &url, &headers, len).unwrap();
        let mut dec = Decoder::open(Box::new(src), &hint_for(Some(&mime), None)).unwrap();
        println!(
            "rate {} channels {} duration {:?}",
            dec.rate, dec.channels, dec.duration
        );
        let mut out = Vec::new();
        let mut frames = 0usize;
        while frames < dec.rate as usize * 10 {
            match dec.next_block(&mut out).unwrap() {
                Some(n) => frames += n,
                None => break,
            }
        }
        // Seek to 60 s and decode one more second.
        let at = dec.seek(std::time::Duration::from_secs(60)).unwrap();
        let mut after = Vec::new();
        let mut n = 0usize;
        while n < 48_000 {
            match dec.next_block(&mut after).unwrap() {
                Some(k) => n += k,
                None => break,
            }
        }
        let rms_after = (after.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>()
            / after.len().max(1) as f64)
            .sqrt();
        println!("seek landed at {at:?}; next second rms {rms_after:.3}");
        let rms =
            (out.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / out.len() as f64).sqrt();
        let peak = out.iter().fold(0f32, |m, x| m.max(x.abs()));
        (frames, rms, peak)
    })
    .await
    .unwrap();
    println!(
        "decoded {} frames (≈{:.1} s), rms {:.3}, peak {:.3}",
        result.0,
        result.0 as f64 / 48_000.0,
        result.1,
        result.2
    );
}
