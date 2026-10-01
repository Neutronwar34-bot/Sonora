//! Gain helpers shared by the engine and the real-time callback. Everything here
//! is allocation-free and lock-free.

use std::sync::atomic::{AtomicU32, Ordering};

/// Duration of a full-scale gain change (0 → 1), to avoid clicks.
pub const RAMP_SECONDS: f32 = 0.010;
/// Fade of pause, resume, track changes and seeks: long enough to sound
/// smooth, short enough that the controls still feel instant.
pub const TRANSPORT_FADE_SECONDS: f32 = 0.12;

/// Perceptual volume curve: slider position (0–1) → linear gain.
/// Cubic is close to a logarithmic taper and reaches exactly 0 and 1.
pub fn volume_curve(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    v * v * v
}

/// dB → linear amplitude.
pub fn db_to_linear(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// An `f32` stored in an `AtomicU32`, for parameters read by the callback.
#[derive(Debug)]
pub struct AtomicF32(AtomicU32);

impl AtomicF32 {
    pub fn new(v: f32) -> Self {
        Self(AtomicU32::new(v.to_bits()))
    }

    pub fn load(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    pub fn store(&self, v: f32) {
        self.0.store(v.to_bits(), Ordering::Relaxed);
    }
}

/// Linear gain ramp toward a target, advanced once per frame.
#[derive(Debug, Clone, Copy)]
pub struct Ramp {
    current: f32,
    step: f32,
}

impl Ramp {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            current: 0.0,
            step: 1.0 / (RAMP_SECONDS * sample_rate as f32),
        }
    }

    pub fn current(&self) -> f32 {
        self.current
    }

    /// Moves one frame toward `target` and returns the gain for that frame.
    #[inline]
    pub fn next(&mut self, target: f32) -> f32 {
        self.next_by(target, self.step)
    }

    /// Like `next`, with a custom step per frame (slower transport fades).
    #[inline]
    pub fn next_by(&mut self, target: f32, step: f32) -> f32 {
        let diff = target - self.current;
        if diff.abs() <= step {
            self.current = target;
        } else {
            self.current += step.copysign(diff);
        }
        self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_endpoints_and_monotonic() {
        assert_eq!(volume_curve(0.0), 0.0);
        assert_eq!(volume_curve(1.0), 1.0);
        assert!(volume_curve(0.5) < 0.5, "perceptual taper is below linear");
        let mut prev = -1.0;
        for i in 0..=100 {
            let v = volume_curve(i as f32 / 100.0);
            assert!(v >= prev);
            prev = v;
        }
    }

    #[test]
    fn db_conversion() {
        assert!((db_to_linear(0.0) - 1.0).abs() < 1e-6);
        assert!((db_to_linear(-6.0) - 0.501).abs() < 1e-3);
    }

    #[test]
    fn ramp_takes_ten_ms_and_never_jumps() {
        let rate = 48_000;
        let mut r = Ramp::new(rate);
        let mut prev = r.current();
        let mut frames = 0;
        while r.next(1.0) < 1.0 {
            let now = r.current();
            // Max per-frame change is 1/480: no audible step (click).
            assert!((now - prev).abs() <= 1.0 / 480.0 + 1e-6);
            prev = now;
            frames += 1;
        }
        assert!((475..=481).contains(&frames), "{frames} frames");
    }

    #[test]
    fn atomic_f32_roundtrip() {
        let a = AtomicF32::new(0.25);
        a.store(-3.5);
        assert_eq!(a.load(), -3.5);
    }
}
