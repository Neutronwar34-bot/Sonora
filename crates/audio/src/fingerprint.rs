//! Acoustic fingerprints for AcoustID (docs/specs/downloads.md,
//! "Enriquecimiento de metadatos"): Chromaprint of the first two minutes,
//! compressed and base64-encoded exactly as `fpcalc` prints it.

use std::path::Path;

use base64::Engine;
use rusty_chromaprint::{Configuration, FingerprintCompressor, Fingerprinter};

use crate::decode::{Decoder, hint_for};
use crate::source::open_file;
use crate::{AudioError, Result};

/// Seconds of audio fingerprinted (the `fpcalc` default).
const MAX_SECONDS: u64 = 120;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioFingerprint {
    /// Compressed fingerprint, URL-safe base64 without padding.
    pub fingerprint: String,
    /// Length of the whole file in seconds.
    pub duration_secs: u32,
}

/// Fingerprints an audio file. Decodes up to two minutes (the whole file
/// when its container does not state a duration): run it off the audio thread.
pub fn fingerprint_file(path: &Path) -> Result<AudioFingerprint> {
    let ext = path.extension().and_then(|e| e.to_str());
    let mut decoder = Decoder::open(open_file(path)?, &hint_for(None, ext))?;
    let rate = decoder.rate;
    let channels = decoder.channels.max(1);
    if rate == 0 {
        return Err(AudioError::Decode("unknown sample rate".into()));
    }
    // The algorithm fpcalc and AcoustID use by default.
    let config = Configuration::preset_test2();
    let mut printer = Fingerprinter::new(&config);
    printer
        .start(rate, channels as u32)
        .map_err(|e| AudioError::Decode(format!("fingerprint: {e:?}")))?;

    let limit = MAX_SECONDS * u64::from(rate);
    let mut fed: u64 = 0;
    let mut total: u64 = 0;
    let mut block = Vec::with_capacity(8192);
    let mut pcm: Vec<i16> = Vec::with_capacity(8192);
    loop {
        block.clear();
        let Some(frames) = decoder.next_block(&mut block)? else {
            break;
        };
        total += frames as u64;
        if fed < limit {
            let take = (limit - fed).min(frames as u64) as usize;
            pcm.clear();
            pcm.extend(
                block[..take * channels]
                    .iter()
                    .map(|s| (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16),
            );
            printer.consume(&pcm);
            fed += take as u64;
        } else if decoder.duration.is_some() {
            break;
        }
    }
    printer.finish();
    let raw = printer.fingerprint();
    if raw.is_empty() {
        return Err(AudioError::Decode("too short to fingerprint".into()));
    }
    let compressed = FingerprintCompressor::from(&config).compress(raw);
    let duration_secs = match decoder.duration {
        Some(d) => d.as_secs(),
        None => total / u64::from(rate),
    };
    Ok(AudioFingerprint {
        fingerprint: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(compressed),
        duration_secs: u32::try_from(duration_secs).unwrap_or(u32::MAX),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 16-bit mono WAV of a melody: a note every half second.
    fn melody_wav(path: &Path, seconds: u32) {
        let rate = 22_050u32;
        let frames = rate * seconds;
        let mut v = Vec::with_capacity(44 + frames as usize * 2);
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&(36 + frames * 2).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&rate.to_le_bytes());
        v.extend_from_slice(&(rate * 2).to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&(frames * 2).to_le_bytes());
        let notes = [262.0f32, 330.0, 392.0, 523.0, 440.0, 349.0, 294.0, 247.0];
        for i in 0..frames {
            let t = i as f32 / rate as f32;
            let f = notes[(i / (rate / 2)) as usize % notes.len()];
            let s = (t * f * std::f32::consts::TAU).sin() * 0.5;
            v.extend_from_slice(&((s * 32767.0) as i16).to_le_bytes());
        }
        std::fs::write(path, v).unwrap();
    }

    #[test]
    fn fingerprints_are_stable_base64_with_the_file_length() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("melody.wav");
        melody_wav(&path, 20);
        let a = fingerprint_file(&path).unwrap();
        let b = fingerprint_file(&path).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.duration_secs, 20);
        assert!(a.fingerprint.len() > 100);
        assert!(
            a.fingerprint
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        );
        // fpcalc fingerprints of algorithm 2 start with "AQAA".
        assert!(a.fingerprint.starts_with("AQAA"), "{}", &a.fingerprint[..8]);
    }

    #[test]
    fn different_audio_gives_a_different_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let long = dir.path().join("long.wav");
        let short = dir.path().join("short.wav");
        melody_wav(&long, 20);
        melody_wav(&short, 12);
        let a = fingerprint_file(&long).unwrap();
        let b = fingerprint_file(&short).unwrap();
        assert_ne!(a.fingerprint, b.fingerprint);
        assert_eq!(b.duration_secs, 12);
    }
}
