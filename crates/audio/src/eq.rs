//! 10-band equalizer (docs/specs/audio-engine.md, "DSP"): RBJ biquads, low
//! shelf at 31 Hz, peaking bands (Q ≈ 1.41) in between and a high shelf at
//! 16 kHz. Coefficients are computed when settings change, never per sample;
//! processing is allocation-free.

use std::f64::consts::PI;

use crate::loudness::soft_limit;

pub const BANDS: [f64; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];
const Q: f64 = std::f64::consts::SQRT_2;
/// Band gains are limited to ±12 dB.
pub const MAX_DB: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Coeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Coeffs {
    const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    /// RBJ Audio EQ Cookbook: peaking, low shelf or high shelf.
    fn new(kind: Kind, freq: f64, gain_db: f64, rate: f64) -> Self {
        if gain_db.abs() < 1e-3 || freq >= rate / 2.0 {
            return Self::IDENTITY;
        }
        let a = 10f64.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq / rate;
        let (sin, cos) = w0.sin_cos();
        let (b0, b1, b2, a0, a1, a2) = match kind {
            Kind::Peaking => {
                let alpha = sin / (2.0 * Q);
                (
                    1.0 + alpha * a,
                    -2.0 * cos,
                    1.0 - alpha * a,
                    1.0 + alpha / a,
                    -2.0 * cos,
                    1.0 - alpha / a,
                )
            }
            Kind::LowShelf | Kind::HighShelf => {
                // Shelf slope S = 1.
                let alpha = sin / 2.0 * std::f64::consts::SQRT_2;
                let sq = 2.0 * a.sqrt() * alpha;
                if kind == Kind::LowShelf {
                    (
                        a * ((a + 1.0) - (a - 1.0) * cos + sq),
                        2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                        a * ((a + 1.0) - (a - 1.0) * cos - sq),
                        (a + 1.0) + (a - 1.0) * cos + sq,
                        -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                        (a + 1.0) + (a - 1.0) * cos - sq,
                    )
                } else {
                    (
                        a * ((a + 1.0) + (a - 1.0) * cos + sq),
                        -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                        a * ((a + 1.0) + (a - 1.0) * cos - sq),
                        (a + 1.0) - (a - 1.0) * cos + sq,
                        2.0 * ((a - 1.0) - (a + 1.0) * cos),
                        (a + 1.0) - (a - 1.0) * cos - sq,
                    )
                }
            }
        };
        Self {
            b0: (b0 / a0) as f32,
            b1: (b1 / a0) as f32,
            b2: (b2 / a0) as f32,
            a1: (a1 / a0) as f32,
            a2: (a2 / a0) as f32,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Peaking,
    LowShelf,
    HighShelf,
}

/// Transposed direct form II state for one channel of one band.
#[derive(Debug, Clone, Copy, Default)]
struct State {
    z1: f32,
    z2: f32,
}

pub struct Equalizer {
    rate: u32,
    channels: usize,
    enabled: bool,
    gains: [f32; 10],
    preamp: f32,
    coeffs: [Coeffs; 10],
    /// `channels * 10` filter states.
    state: Vec<State>,
    /// Some band or the preamp boosts: limit afterwards.
    boosts: bool,
}

impl Equalizer {
    pub fn new(rate: u32, channels: usize) -> Self {
        Self {
            rate,
            channels,
            enabled: false,
            gains: [0.0; 10],
            preamp: 0.0,
            coeffs: [Coeffs::IDENTITY; 10],
            state: vec![State::default(); channels * 10],
            boosts: false,
        }
    }

    /// New band gains (dB, ±12) and preamp (dB). Filter memory is kept so
    /// changes don't click.
    pub fn set(&mut self, enabled: bool, gains: [f32; 10], preamp: f32) {
        self.enabled = enabled;
        self.gains = gains.map(|g| g.clamp(-MAX_DB, MAX_DB));
        self.preamp = preamp.clamp(-MAX_DB, MAX_DB);
        self.recompute();
    }

    /// Output format change (device reopened).
    pub fn set_format(&mut self, rate: u32, channels: usize) {
        if rate != self.rate || channels != self.channels {
            self.rate = rate;
            self.channels = channels;
            self.state = vec![State::default(); channels * 10];
            self.recompute();
        }
    }

    fn recompute(&mut self) {
        let rate = f64::from(self.rate);
        for (i, freq) in BANDS.iter().enumerate() {
            let kind = match i {
                0 => Kind::LowShelf,
                9 => Kind::HighShelf,
                _ => Kind::Peaking,
            };
            self.coeffs[i] = Coeffs::new(kind, *freq, f64::from(self.gains[i]), rate);
        }
        self.boosts = self.preamp > 0.0 || self.gains.iter().any(|g| *g > 0.0);
    }

    /// Nothing to do: disabled or flat.
    pub fn is_bypassed(&self) -> bool {
        !self.enabled || (self.preamp == 0.0 && self.gains.iter().all(|g| *g == 0.0))
    }

    /// Processes interleaved samples in place.
    pub fn process(&mut self, samples: &mut [f32]) {
        if self.is_bypassed() {
            return;
        }
        let pre = crate::gain::db_to_linear(self.preamp);
        let ch = self.channels;
        for frame in samples.chunks_exact_mut(ch) {
            for (c, s) in frame.iter_mut().enumerate() {
                let mut x = *s * pre;
                for (b, k) in self.coeffs.iter().enumerate() {
                    if *k == Coeffs::IDENTITY {
                        continue;
                    }
                    let st = &mut self.state[c * 10 + b];
                    let y = k.b0 * x + st.z1;
                    st.z1 = k.b1 * x - k.a1 * y + st.z2;
                    st.z2 = k.b2 * x - k.a2 * y;
                    x = y;
                }
                *s = if self.boosts { soft_limit(x) } else { x };
            }
        }
    }

    /// Forgets filter memory (after a seek or load, so old audio doesn't ring).
    pub fn reset(&mut self) {
        self.state.fill(State::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Steady-state amplitude of a sine at `freq` after the EQ (mono, 48 kHz).
    fn response(eq: &mut Equalizer, freq: f64) -> f64 {
        let rate = 48_000.0;
        let n = 48_000;
        let mut buf: Vec<f32> = (0..n)
            .map(|i| (0.1 * (2.0 * PI * freq * i as f64 / rate).sin()) as f32)
            .collect();
        eq.reset();
        eq.process(&mut buf);
        // Skip the first half (transient); RMS is exact even at few samples per cycle.
        let tail = &buf[n / 2..];
        let rms =
            (tail.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / tail.len() as f64).sqrt();
        rms / (0.1 / std::f64::consts::SQRT_2)
    }

    fn db(x: f64) -> f64 {
        20.0 * x.log10()
    }

    #[test]
    fn each_band_boosts_its_frequency() {
        for (i, freq) in BANDS.iter().enumerate() {
            let mut eq = Equalizer::new(48_000, 1);
            let mut gains = [0.0; 10];
            gains[i] = 6.0;
            eq.set(true, gains, 0.0);
            let got = db(response(&mut eq, *freq));
            // Peaking bands hit +6 dB at the center; shelves reach it past the corner.
            let expected = if i == 0 || i == 9 { 3.0..6.5 } else { 5.5..6.5 };
            assert!(expected.contains(&got), "band {freq} Hz: {got:.2} dB");
            // An octave-and-a-half away the effect is much smaller.
            if (1..9).contains(&i) {
                let far = db(response(&mut eq, freq * 3.0));
                assert!(far < 2.5, "band {freq} Hz at 3×: {far:.2} dB");
            }
        }
    }

    #[test]
    fn cut_reduces_and_flat_is_bypassed() {
        let mut eq = Equalizer::new(48_000, 1);
        let mut gains = [0.0; 10];
        gains[5] = -12.0;
        eq.set(true, gains, 0.0);
        let got = db(response(&mut eq, 1_000.0));
        assert!((got + 12.0).abs() < 0.6, "{got:.2} dB");
        eq.set(true, [0.0; 10], 0.0);
        assert!(eq.is_bypassed());
        eq.set(false, gains, 0.0);
        assert!(eq.is_bypassed());
    }

    #[test]
    fn boosts_never_clip() {
        let mut eq = Equalizer::new(48_000, 2);
        eq.set(true, [12.0; 10], 6.0);
        let mut buf = vec![0.9f32; 4_800];
        eq.process(&mut buf);
        assert!(buf.iter().all(|s| s.abs() <= 1.0));
    }
}
