//! Streaming sample-rate conversion to the device rate (rubato). A no-op when
//! the rates already match.

use audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Async, FixedAsync, Indexing, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};

use crate::{AudioError, Result};

const CHUNK: usize = 1024;

pub struct StreamResampler {
    inner: Option<Async<f32>>,
    channels: usize,
    /// Interleaved input not yet processed (less than one chunk).
    pending: Vec<f32>,
    scratch: Vec<f32>,
    /// Output frames still to drop after a reset (filter delay).
    delay_left: usize,
    ratio: f64,
    /// Frames fed and emitted since the last reset, to trim the final chunk.
    frames_in: u64,
    frames_out: u64,
}

impl StreamResampler {
    pub fn new(from: u32, to: u32, channels: usize) -> Result<Self> {
        Self::with_speed(from, to, channels, 1.0)
    }

    /// Converts `from` → `to` while playing `speed` times faster (pitch follows,
    /// like a turntable: "velocidad por resampleo").
    pub fn with_speed(from: u32, to: u32, channels: usize, speed: f64) -> Result<Self> {
        let ratio = to as f64 / (from as f64 * speed);
        let inner = if (ratio - 1.0).abs() < 1e-9 {
            None
        } else {
            let params = SincInterpolationParameters::new(64, WindowFunction::BlackmanHarris2)
                .oversampling_factor(128)
                .interpolation(SincInterpolationType::Linear);
            Some(
                Async::<f32>::new_sinc(ratio, 2.0, &params, CHUNK, channels, FixedAsync::Input)
                    .map_err(|e| AudioError::Decode(format!("resampler: {e}")))?,
            )
        };
        let mut s = Self {
            inner,
            channels,
            pending: Vec::new(),
            scratch: Vec::new(),
            delay_left: 0,
            ratio,
            frames_in: 0,
            frames_out: 0,
        };
        s.reset();
        Ok(s)
    }

    pub fn is_passthrough(&self) -> bool {
        self.inner.is_none()
    }

    /// Drops buffered state (after a seek).
    pub fn reset(&mut self) {
        self.pending.clear();
        self.frames_in = 0;
        self.frames_out = 0;
        if let Some(r) = &mut self.inner {
            r.reset();
            self.delay_left = r.output_delay();
            self.scratch
                .resize(r.output_frames_max() * self.channels, 0.0);
        }
    }

    fn run(&mut self, out: &mut Vec<f32>, partial: Option<usize>) -> Result<()> {
        let Some(r) = &mut self.inner else {
            return Ok(());
        };
        let ch = self.channels;
        let frames_in = self.pending.len() / ch;
        let (used, produced) = {
            let input = InterleavedSlice::new(&self.pending, ch, frames_in)
                .map_err(|e| AudioError::Decode(format!("resampler input: {e}")))?;
            let cap = self.scratch.len() / ch;
            let mut output = InterleavedSlice::new_mut(&mut self.scratch, ch, cap)
                .map_err(|e| AudioError::Decode(format!("resampler output: {e}")))?;
            let mut indexing = Indexing::new();
            indexing.partial_len = partial;
            r.process_into_buffer(&input, &mut output, Some(&indexing))
                .map_err(|e| AudioError::Decode(format!("resample: {e}")))?
        };
        let skip = self.delay_left.min(produced);
        self.delay_left -= skip;
        out.extend_from_slice(&self.scratch[skip * ch..produced * ch]);
        self.frames_out += (produced - skip) as u64;
        self.pending.drain(..used.min(frames_in) * ch);
        Ok(())
    }

    /// Resamples `input` (interleaved) and appends the result to `out`.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) -> Result<()> {
        if self.inner.is_none() {
            out.extend_from_slice(input);
            return Ok(());
        }
        self.pending.extend_from_slice(input);
        self.frames_in += (input.len() / self.channels) as u64;
        while let Some(r) = &self.inner {
            if self.pending.len() / self.channels < r.input_frames_next() {
                break;
            }
            self.run(out, None)?;
        }
        Ok(())
    }

    /// Flushes the remaining partial chunk at end of stream.
    pub fn finish(&mut self, out: &mut Vec<f32>) -> Result<()> {
        if self.inner.is_none() || self.pending.is_empty() {
            return Ok(());
        }
        let frames = self.pending.len() / self.channels;
        let next = self.inner.as_ref().map_or(0, Resampler::input_frames_next);
        self.pending.resize(next * self.channels, 0.0);
        let before = out.len();
        self.run(out, Some(frames))?;
        self.pending.clear();
        // The last call emits a whole chunk; keep only what the input accounts for.
        let expected = (self.frames_in as f64 * self.ratio).round() as u64;
        let emitted_before = self.frames_out - ((out.len() - before) / self.channels) as u64;
        let keep = expected.saturating_sub(emitted_before) as usize * self.channels;
        out.truncate(before + keep.min(out.len() - before));
        self.frames_out = emitted_before + (keep / self.channels) as u64;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passthrough_when_rates_match() {
        let mut r = StreamResampler::new(48_000, 48_000, 2).unwrap();
        assert!(r.is_passthrough());
        let mut out = Vec::new();
        r.process(&[0.1, 0.2, 0.3, 0.4], &mut out).unwrap();
        assert_eq!(out, vec![0.1, 0.2, 0.3, 0.4]);
    }

    #[test]
    fn converts_length_and_keeps_a_sine() {
        let (from, to) = (44_100u32, 48_000u32);
        let mut r = StreamResampler::new(from, to, 1).unwrap();
        let input: Vec<f32> = (0..from)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / from as f32).sin() * 0.5)
            .collect();
        let mut out = Vec::new();
        for block in input.chunks(700) {
            r.process(block, &mut out).unwrap();
        }
        r.finish(&mut out).unwrap();
        // One second in → about one second out.
        let len = out.len() as i64;
        assert!((len - to as i64).abs() < 200, "{len} frames");
        // Amplitude preserved (no gain change or silence).
        let peak = out[1000..40_000].iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!((peak - 0.5).abs() < 0.02, "peak {peak}");
    }
}
