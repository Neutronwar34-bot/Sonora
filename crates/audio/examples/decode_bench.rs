//! Decodes a file as the engine does and reports how many times faster than
//! real time it runs. `cargo run --release -p sonora-audio --example decode_bench -- <file>`
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Instant;

use sonora_audio::decode::{Decoder, hint_for};
use sonora_audio::source::open_file;

fn main() {
    let path = std::env::args().nth(1).expect("file");
    let path = std::path::Path::new(&path);
    let ext = path.extension().and_then(|e| e.to_str());
    let mut dec =
        Decoder::open(open_file(path).expect("open"), &hint_for(None, ext)).expect("decoder");
    let (rate, ch) = (dec.rate, dec.channels);
    let started = Instant::now();
    let mut frames = 0usize;
    let mut blocks = 0usize;
    let mut slowest = std::time::Duration::ZERO;
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let t = Instant::now();
        match dec.next_block(&mut buf).expect("decode") {
            Some(n) => {
                frames += n;
                blocks += 1;
                slowest = slowest.max(t.elapsed());
            }
            None => break,
        }
    }
    let audio = frames as f64 / f64::from(rate);
    let took = started.elapsed().as_secs_f64();
    println!(
        "{rate} Hz x{ch}: {audio:.1} s of audio decoded in {took:.2} s ({:.0}x real time), {blocks} blocks, slowest {slowest:?}",
        audio / took
    );
}
