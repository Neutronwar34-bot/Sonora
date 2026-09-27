//! WebM/Opus → Ogg/Opus without re-encoding (downloads in Opus format): the
//! Opus packets move to an Ogg stream with `OpusHead`/`OpusTags` headers and
//! granule positions computed from each packet's TOC byte (RFC 6716 §3.1,
//! RFC 7845). No ffmpeg needed.

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use ogg::writing::{PacketWriteEndInfo, PacketWriter};
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::{AudioError, Result};

/// Samples (at 48 kHz) in one Opus packet, from its TOC byte.
pub fn opus_packet_samples(packet: &[u8]) -> u32 {
    let Some(&toc) = packet.first() else {
        return 0;
    };
    let config = toc >> 3;
    // Frame size in 48 kHz samples: SILK (0–11), Hybrid (12–15), CELT (16–31).
    let frame = match config {
        0..=11 => [480, 960, 1920, 2880][usize::from(config % 4)],
        12..=15 => [480, 960][usize::from(config % 2)],
        _ => [120, 240, 480, 960][usize::from(config % 4)],
    };
    let frames = match toc & 0b11 {
        0 => 1,
        1 | 2 => 2,
        _ => packet.get(1).map_or(0, |b| u32::from(b & 0x3F)),
    };
    frame * frames
}

/// `OpusHead` from WebM's codec private data, or a minimal one.
fn opus_head(extra: Option<&[u8]>, channels: u8) -> Vec<u8> {
    match extra {
        Some(h) if h.len() >= 19 && &h[..8] == b"OpusHead" => h.to_vec(),
        _ => {
            let mut h = b"OpusHead".to_vec();
            h.push(1); // version
            h.push(channels.max(1));
            h.extend_from_slice(&312u16.to_le_bytes()); // typical pre-skip
            h.extend_from_slice(&48_000u32.to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes()); // gain
            h.push(0); // mapping family
            h
        }
    }
}

fn opus_tags() -> Vec<u8> {
    let vendor = b"Sonora";
    let mut t = b"OpusTags".to_vec();
    t.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    t.extend_from_slice(vendor);
    t.extend_from_slice(&0u32.to_le_bytes()); // no comments yet (lofty adds them)
    t
}

/// Rewrites the Opus track of a WebM file as an `.opus` (Ogg) file.
pub fn webm_to_ogg_opus(input: &Path, output: &Path) -> Result<()> {
    let file = File::open(input).map_err(|e| AudioError::File(e.to_string()))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("webm");
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| AudioError::Decode(format!("not a WebM file: {e}")))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| AudioError::Decode("no audio track".into()))?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| AudioError::Decode("no audio codec parameters".into()))?;
    if params.codec != CODEC_ID_OPUS {
        return Err(AudioError::Decode("the WebM track is not Opus".into()));
    }
    let channels = params.channels.as_ref().map_or(2, |c| c.count()) as u8;
    let head = opus_head(params.extra_data.as_deref(), channels);
    let track_id = track.id;

    let out = File::create(output).map_err(|e| AudioError::File(e.to_string()))?;
    let mut w = PacketWriter::new(BufWriter::new(out));
    let serial = 0x536f_6e6f; // "Sono"
    let io = |e: std::io::Error| AudioError::File(e.to_string());
    w.write_packet(head, serial, PacketWriteEndInfo::EndPage, 0)
        .map_err(io)?;
    w.write_packet(opus_tags(), serial, PacketWriteEndInfo::EndPage, 0)
        .map_err(io)?;

    // Packets are written one behind, so the last one can close the stream.
    let mut granule: u64 = 0;
    let mut pending: Option<Vec<u8>> = None;
    let mut since_page: u32 = 0;
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(AudioError::Decode(e.to_string())),
        };
        if packet.track_id != track_id || packet.data.is_empty() {
            continue;
        }
        if let Some(prev) = pending.take() {
            // About one page per second keeps seeking cheap.
            let end = if since_page >= 48_000 {
                since_page = 0;
                PacketWriteEndInfo::EndPage
            } else {
                PacketWriteEndInfo::NormalPacket
            };
            w.write_packet(prev, serial, end, granule).map_err(io)?;
        }
        let samples = opus_packet_samples(&packet.data);
        granule += u64::from(samples);
        since_page += samples;
        pending = Some(packet.data.to_vec());
    }
    let last = pending.ok_or_else(|| AudioError::Decode("no Opus packets".into()))?;
    w.write_packet(last, serial, PacketWriteEndInfo::EndStream, granule)
        .map_err(io)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_durations_from_toc() {
        // CELT 20 ms (config 31), one frame.
        assert_eq!(opus_packet_samples(&[31 << 3]), 960);
        // SILK 60 ms (config 3), two frames (code 1).
        assert_eq!(opus_packet_samples(&[(3 << 3) | 1]), 5760);
        // Hybrid 10 ms (config 12), code 3 with 4 frames.
        assert_eq!(opus_packet_samples(&[(12 << 3) | 3, 4]), 1920);
        assert_eq!(opus_packet_samples(&[]), 0);
    }

    #[test]
    fn headers_are_valid() {
        let h = opus_head(None, 2);
        assert_eq!(&h[..8], b"OpusHead");
        assert_eq!(h.len(), 19);
        assert_eq!(h[9], 2);
        let given = opus_head(Some(&h), 1);
        assert_eq!(given, h, "WebM's own OpusHead is kept");
        let t = opus_tags();
        assert_eq!(&t[..8], b"OpusTags");
    }
}
