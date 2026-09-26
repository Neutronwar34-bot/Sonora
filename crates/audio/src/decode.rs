//! Demux + decode with symphonia into interleaved `f32` blocks.

use std::time::Duration;

use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, Timestamp};

use crate::{AudioError, Result};

/// Opus has no Symphonia decoder: packets from the demuxer (WebM/Ogg) go to
/// the pure-Rust `opus-decoder`.
struct OpusCodec {
    decoder: opus_decoder::OpusDecoder,
    channels: usize,
    /// Samples per channel to drop at the start (OpusHead pre-skip).
    pre_skip: u64,
    pcm: Vec<f32>,
}

enum Codec {
    Symphonia(Box<dyn AudioDecoder>),
    Opus(Box<OpusCodec>),
}

impl Codec {
    fn reset(&mut self) {
        match self {
            Self::Symphonia(d) => d.reset(),
            Self::Opus(o) => o.decoder.reset(),
        }
    }
}

/// Channel count and pre-skip from an `OpusHead` (RFC 7845 §5.1).
fn opus_head(extra: Option<&[u8]>) -> (Option<usize>, u64) {
    match extra {
        Some(h) if h.len() >= 12 && &h[..8] == b"OpusHead" => (
            Some(usize::from(h[9])),
            u64::from(u16::from_le_bytes([h[10], h[11]])),
        ),
        _ => (None, 0),
    }
}

pub struct Decoder {
    format: Box<dyn FormatReader>,
    decoder: Codec,
    track_id: u32,
    pub rate: u32,
    pub channels: usize,
    pub duration: Option<Duration>,
    time_base: Option<symphonia::core::units::TimeBase>,
    /// Frames to drop after a seek so output starts at the requested time.
    skip_frames: u64,
}

/// Hint from a MIME type ("audio/mp4; codecs=...") or file extension.
pub fn hint_for(mime: Option<&str>, extension: Option<&str>) -> Hint {
    let mut hint = Hint::new();
    if let Some(ext) = extension {
        hint.with_extension(ext);
    }
    if let Some(mime) = mime {
        let base = mime.split(';').next().unwrap_or(mime).trim();
        hint.mime_type(base);
        match base {
            "audio/mp4" | "audio/m4a" => {
                hint.with_extension("m4a");
            }
            "audio/webm" => {
                hint.with_extension("webm");
            }
            "audio/mpeg" => {
                hint.with_extension("mp3");
            }
            _ => {}
        }
    }
    hint
}

impl Decoder {
    pub fn open(source: Box<dyn MediaSource>, hint: &Hint) -> Result<Self> {
        let mss = MediaSourceStream::new(source, Default::default());
        let format = symphonia::default::get_probe()
            .probe(
                hint,
                mss,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|e| AudioError::Decode(format!("unsupported or corrupt media: {e}")))?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| AudioError::Decode("no audio track".into()))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| AudioError::Decode("no audio codec parameters".into()))?;
        let mut rate = params
            .sample_rate
            .ok_or_else(|| AudioError::Decode("unknown sample rate".into()))?;
        let mut channels = params.channels.as_ref().map_or(2, |c| c.count());
        let decoder = if params.codec == CODEC_ID_OPUS {
            // Opus always decodes at 48 kHz; more than 2 channels are downmixed.
            let (head_channels, pre_skip) = opus_head(params.extra_data.as_deref());
            channels = head_channels.unwrap_or(channels).clamp(1, 2);
            rate = 48_000;
            let decoder = opus_decoder::OpusDecoder::new(rate, channels)
                .map_err(|e| AudioError::Decode(format!("opus: {e:?}")))?;
            let max = decoder.max_frame_size_per_channel() * channels;
            Codec::Opus(Box::new(OpusCodec {
                decoder,
                channels,
                pre_skip,
                pcm: vec![0.0; max],
            }))
        } else {
            Codec::Symphonia(
                symphonia::default::get_codecs()
                    .make_audio_decoder(params, &AudioDecoderOptions::default())
                    .map_err(|e| AudioError::Decode(format!("no decoder: {e}")))?,
            )
        };
        let time_base = track.time_base;
        let duration = match (time_base, track.duration) {
            (Some(tb), Some(d)) => tb
                .calc_time(Timestamp::new(d.get() as i64))
                .map(|t| Duration::from_secs_f64(t.as_secs_f64().max(0.0))),
            _ => track
                .num_frames
                .map(|n| Duration::from_secs_f64(n as f64 / rate as f64)),
        };
        let track_id = track.id;
        Ok(Self {
            format,
            decoder,
            track_id,
            rate,
            channels,
            duration,
            time_base,
            skip_frames: 0,
        })
    }

    /// Decodes the next packet, appending interleaved samples to `out`.
    /// Returns the number of frames appended, or `None` at end of stream.
    pub fn next_block(&mut self, out: &mut Vec<f32>) -> Result<Option<usize>> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => return Ok(None),
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(None);
                }
                Err(SymError::ResetRequired) => {
                    self.decoder.reset();
                    continue;
                }
                Err(e) => return Err(AudioError::Decode(e.to_string())),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let decoder = match &mut self.decoder {
                Codec::Opus(o) => match o.decoder.decode_float(&packet.data, &mut o.pcm, false) {
                    Ok(n) if n > 0 => {
                        let skip = o.pre_skip.min(n as u64) as usize;
                        o.pre_skip -= skip as u64;
                        if skip == n {
                            continue;
                        }
                        out.extend_from_slice(&o.pcm[skip * o.channels..n * o.channels]);
                        let mut produced = n - skip;
                        if self.skip_frames > 0 {
                            let start = out.len() - produced * self.channels;
                            let drop = self.skip_frames.min(produced as u64) as usize;
                            out.drain(start..start + drop * self.channels);
                            self.skip_frames -= drop as u64;
                            produced -= drop;
                            if produced == 0 {
                                continue;
                            }
                        }
                        return Ok(Some(produced));
                    }
                    Ok(_) => continue,
                    Err(e) => {
                        tracing::debug!("skipping undecodable opus packet: {e:?}");
                        continue;
                    }
                },
                Codec::Symphonia(d) => d,
            };
            let buf = match decoder.decode(&packet) {
                Ok(b) => b,
                // Skip corrupt packets instead of stopping playback.
                Err(SymError::DecodeError(e)) => {
                    tracing::debug!("skipping undecodable packet: {e}");
                    continue;
                }
                Err(e) => return Err(AudioError::Decode(e.to_string())),
            };
            let frames = buf.frames();
            if frames == 0 {
                continue;
            }
            let channels = buf.spec().channels().count().max(1);
            let start = out.len();
            out.resize(start + frames * channels, 0.0);
            buf.copy_to_slice_interleaved(&mut out[start..]);
            // Normalize the channel count to the one announced at open time.
            if channels != self.channels {
                let block: Vec<f32> = out.drain(start..).collect();
                remix(&block, channels, self.channels, out);
            }
            let mut produced = frames;
            if self.skip_frames > 0 {
                let drop = self.skip_frames.min(frames as u64) as usize;
                out.drain(start..start + drop * self.channels);
                self.skip_frames -= drop as u64;
                produced -= drop;
                if produced == 0 {
                    continue;
                }
            }
            return Ok(Some(produced));
        }
    }

    /// Seeks to `pos` (accurate: frames before the target are dropped).
    /// Returns the position decoding resumes from.
    pub fn seek(&mut self, pos: Duration) -> Result<Duration> {
        let time = Time::try_from_secs_f64(pos.as_secs_f64())
            .ok_or_else(|| AudioError::Decode("invalid seek time".into()))?;
        let seeked = self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time,
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|e| AudioError::Decode(format!("seek failed: {e}")))?;
        self.decoder.reset();
        let to_secs = |ts: Timestamp| {
            self.time_base
                .and_then(|tb| tb.calc_time(ts))
                .map_or(0.0, |t| t.as_secs_f64())
        };
        let required = to_secs(seeked.required_ts);
        let actual = to_secs(seeked.actual_ts);
        // The demuxer may land before the target (packet boundary): skip the gap.
        self.skip_frames = ((required - actual).max(0.0) * self.rate as f64).round() as u64;
        Ok(Duration::from_secs_f64(required.max(0.0)))
    }
}

/// Converts between channel layouts (mono ↔ stereo; others keep the first channels).
pub(crate) fn remix(block: &[f32], from: usize, to: usize, out: &mut Vec<f32>) {
    for frame in block.chunks_exact(from) {
        for c in 0..to {
            let s = match (from, to) {
                (1, _) => frame[0],
                (_, 1) => frame.iter().sum::<f32>() / from as f32,
                _ => frame.get(c).copied().unwrap_or(0.0),
            };
            out.push(s);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Cursor;

    use super::*;

    /// 16-bit PCM WAV whose sample value encodes its frame index (for seek tests).
    pub fn ramp_wav(rate: u32, seconds: f32, channels: u16) -> Vec<u8> {
        let frames = (rate as f32 * seconds) as u32;
        let data_len = frames * channels as u32 * 2;
        let mut v = Vec::with_capacity(44 + data_len as usize);
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&(36 + data_len).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&channels.to_le_bytes());
        v.extend_from_slice(&rate.to_le_bytes());
        v.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
        v.extend_from_slice(&(channels * 2).to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&data_len.to_le_bytes());
        for i in 0..frames {
            // One step per 10 ms: value = (frame / (rate/100)) as i16, sign alternating
            // channels would be confusing, so all channels carry the same value.
            let step = (i / (rate / 100)) as i16;
            for _ in 0..channels {
                v.extend_from_slice(&step.to_le_bytes());
            }
        }
        v
    }

    fn open(bytes: Vec<u8>) -> Decoder {
        Decoder::open(Box::new(Cursor::new(bytes)), &hint_for(None, Some("wav"))).unwrap()
    }

    /// Converts a decoded sample back to its 10 ms step index.
    fn step_of(sample: f32) -> i32 {
        (sample * 32768.0).round() as i32
    }

    #[test]
    fn decodes_wav_metadata_and_all_frames() {
        let mut d = open(ramp_wav(8000, 2.0, 2));
        assert_eq!((d.rate, d.channels), (8000, 2));
        assert!((d.duration.unwrap().as_secs_f64() - 2.0).abs() < 0.01);
        let mut out = Vec::new();
        let mut frames = 0;
        while let Some(n) = d.next_block(&mut out).unwrap() {
            frames += n;
        }
        assert_eq!(frames, 16_000);
        assert_eq!(out.len(), 32_000);
    }

    #[test]
    fn seek_lands_within_200ms() {
        let mut d = open(ramp_wav(8000, 5.0, 1));
        for target_ms in [1500u64, 3210, 250] {
            let at = d.seek(Duration::from_millis(target_ms)).unwrap();
            assert!((at.as_millis() as i64 - target_ms as i64).abs() < 5);
            let mut out = Vec::new();
            d.next_block(&mut out).unwrap().unwrap();
            let got_ms = step_of(out[0]) as i64 * 10;
            assert!(
                (got_ms - target_ms as i64).abs() <= 200,
                "wanted {target_ms} got {got_ms}"
            );
        }
    }

    #[test]
    fn remix_mono_to_stereo_and_back() {
        let mut out = Vec::new();
        remix(&[0.5, -0.5], 1, 2, &mut out);
        assert_eq!(out, vec![0.5, 0.5, -0.5, -0.5]);
        out.clear();
        remix(&[1.0, 0.0], 2, 1, &mut out);
        assert_eq!(out, vec![0.5]);
    }
}
