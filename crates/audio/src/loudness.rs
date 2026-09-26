//! Loudness normalization (docs/specs/audio-engine.md, "Normalización"):
//! EBU R128 measurement for files, gain computation and a soft limiter.

use std::path::Path;

use ebur128::{EbuR128, Mode};

use crate::decode::{Decoder, hint_for};
use crate::source::open_file;
use crate::{AudioError, Result};

/// YouTube normalizes to about −14 LUFS; its `loudnessDb` is relative to that.
pub const YOUTUBE_REFERENCE_LUFS: f64 = -14.0;
/// Normalization never moves a track more than this (dB).
pub const MAX_GAIN_DB: f64 = 12.0;

/// Integrated loudness (LUFS) of a YouTube stream from its `loudnessDb`.
pub fn lufs_from_youtube(loudness_db: f64) -> f64 {
    YOUTUBE_REFERENCE_LUFS + loudness_db
}

/// Gain (dB) that brings a track measured at `lufs` to `target_lufs`.
pub fn gain_db(target_lufs: f64, lufs: f64) -> f64 {
    (target_lufs - lufs).clamp(-MAX_GAIN_DB, MAX_GAIN_DB)
}

/// Measures the integrated loudness (EBU R128) of an audio file, in LUFS.
/// Decodes the whole file: run it off the audio thread.
pub fn measure_file(path: &Path) -> Result<f64> {
    let ext = path.extension().and_then(|e| e.to_str());
    let mut decoder = Decoder::open(open_file(path)?, &hint_for(None, ext))?;
    let channels = decoder.channels.max(1);
    let mut meter = EbuR128::new(channels as u32, decoder.rate, Mode::I)
        .map_err(|e| AudioError::Decode(format!("loudness meter: {e}")))?;
    let mut block = Vec::with_capacity(8192);
    loop {
        block.clear();
        match decoder.next_block(&mut block)? {
            Some(_) => meter
                .add_frames_f32(&block)
                .map_err(|e| AudioError::Decode(format!("loudness meter: {e}")))?,
            None => break,
        }
    }
    let lufs = meter
        .loudness_global()
        .map_err(|e| AudioError::Decode(format!("loudness meter: {e}")))?;
    if lufs.is_finite() {
        Ok(lufs)
    } else {
        Err(AudioError::Decode("silent file: no loudness".into()))
    }
}

/// Knee of the soft limiter (linear amplitude, about −1 dBFS).
const KNEE: f32 = 0.89;

/// Soft limiter: transparent below the knee, then a tanh curve that never
/// exceeds full scale. Allocation-free; applied only when gain boosts.
#[inline]
pub fn soft_limit(x: f32) -> f32 {
    let a = x.abs();
    if a <= KNEE {
        return x;
    }
    let range = 1.0 - KNEE;
    let y = KNEE + range * ((a - KNEE) / range).tanh();
    y.copysign(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 16-bit mono WAV with a 1 kHz sine at `amplitude` (0–1).
    fn sine_wav(dir: &Path, name: &str, amplitude: f32, seconds: f32) -> std::path::PathBuf {
        let rate = 48_000u32;
        let frames = (rate as f32 * seconds) as u32;
        let data_len = frames * 2;
        let mut v = Vec::with_capacity(44 + data_len as usize);
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&(36 + data_len).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&rate.to_le_bytes());
        v.extend_from_slice(&(rate * 2).to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&data_len.to_le_bytes());
        for i in 0..frames {
            let t = i as f32 / rate as f32;
            let s = (amplitude * (2.0 * std::f32::consts::PI * 1000.0 * t).sin() * 32767.0) as i16;
            v.extend_from_slice(&s.to_le_bytes());
        }
        let p = dir.join(name);
        std::fs::write(&p, v).unwrap();
        p
    }

    #[test]
    fn gains_bring_loud_and_quiet_tracks_together() {
        let dir = tempfile::tempdir().unwrap();
        // 14 dB apart: a loud master and a quiet one (within the ±12 dB range).
        let loud = measure_file(&sine_wav(dir.path(), "loud.wav", 0.4, 3.0)).unwrap();
        let quiet = measure_file(&sine_wav(dir.path(), "quiet.wav", 0.08, 3.0)).unwrap();
        assert!((loud - quiet - 14.0).abs() < 0.5, "{loud} vs {quiet}");
        let target = -14.0;
        let after_loud = loud + gain_db(target, loud);
        let after_quiet = quiet + gain_db(target, quiet);
        // Both land on the target (within the ±12 dB range they need).
        assert!(
            (after_loud - after_quiet).abs() < 0.5,
            "{after_loud} vs {after_quiet}"
        );
    }

    #[test]
    fn gain_is_clamped_and_youtube_is_relative() {
        assert_eq!(gain_db(-14.0, -40.0), MAX_GAIN_DB);
        assert_eq!(gain_db(-14.0, 5.0), -MAX_GAIN_DB);
        assert!((lufs_from_youtube(3.2) - -10.8).abs() < 1e-9);
        assert!((gain_db(-14.0, lufs_from_youtube(3.2)) - -3.2).abs() < 1e-9);
    }

    #[test]
    fn limiter_is_transparent_then_never_clips() {
        assert_eq!(soft_limit(0.5), 0.5);
        assert_eq!(soft_limit(-0.8), -0.8);
        for x in [0.95f32, 1.2, 2.0, 8.0, -3.0] {
            let y = soft_limit(x);
            assert!(y.abs() <= 1.0, "{x} -> {y}");
            assert!(y.abs() > KNEE && y.signum() == x.signum());
        }
        // Monotonic above the knee.
        assert!(soft_limit(1.5) > soft_limit(1.2));
    }

    #[test]
    fn silent_files_have_no_loudness() {
        let dir = tempfile::tempdir().unwrap();
        assert!(measure_file(&sine_wav(dir.path(), "silent.wav", 0.0, 1.0)).is_err());
    }
}
