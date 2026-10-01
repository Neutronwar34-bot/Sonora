//! Native audio engine (see `docs/specs/audio-engine.md`): symphonia decoding,
//! rubato resampling and cpal output behind a lock-free ring buffer.

pub mod decode;
mod engine;
pub mod eq;
pub mod fingerprint;
pub mod gain;
pub mod loudness;
pub mod output;
pub mod priority;
pub mod remux;
pub mod resample;
pub mod source;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};
use serde::Serialize;
use specta::Type;

use crate::engine::{Command, Engine};
pub use crate::output::OutputTarget;
use crate::output::Shared;

/// Errors produced by this crate.
#[derive(Debug, Clone, thiserror::Error)]
pub enum AudioError {
    #[error("source error: {0}")]
    Source(String),
    #[error("file error: {0}")]
    File(String),
    #[error("decode error: {0}")]
    Decode(String),
    #[error("audio output error: {0}")]
    Output(String),
}

impl AudioError {
    /// Source errors (expired URL, network) can be fixed by re-resolving the stream.
    pub fn is_source(&self) -> bool {
        matches!(self, Self::Source(_))
    }
}

/// A part of a track to jump over (SponsorBlock). A segment that reaches
/// the end of the track ends it there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkipSegment {
    pub start: Duration,
    pub end: Duration,
    pub category: String,
}

/// Kept for symmetry with the other crates.
pub type Error = AudioError;
pub type Result<T> = std::result::Result<T, AudioError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    File(PathBuf),
    Http {
        url: String,
        headers: Vec<(String, String)>,
        content_length: Option<u64>,
        mime: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayableItem {
    /// Track id (video id or `local:<hash>`), echoed in events.
    pub id: String,
    pub source: Source,
    /// Normalization gain in dB (clamped to ±12 dB).
    pub gain_db: f32,
    /// Used when the container doesn't state its duration.
    pub duration_hint: Option<Duration>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackState {
    Stopped,
    Loading,
    Playing,
    Paused,
    Buffering,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    StateChanged(PlaybackState),
    /// About 4 Hz while playing, and after seeks/pauses.
    Position {
        pos_ms: u64,
        dur_ms: u64,
    },
    TrackStarted(String),
    TrackEnded(String),
    /// About 15 s before the current track ends (once): time to `preload_next`.
    NearEnd(String),
    /// The preloaded track took over without a gap (or after a crossfade),
    /// at the moment it became audible. Followed by `TrackStarted(to)`.
    Transition {
        from: String,
        to: String,
    },
    /// A skip segment was jumped over, when the jump became audible.
    SegmentSkipped {
        track_id: String,
        category: String,
        from_ms: u64,
        to_ms: u64,
    },
    /// `recoverable`: the source failed (e.g. expired URL); re-resolve and reload.
    Error {
        track_id: Option<String>,
        message: String,
        recoverable: bool,
    },
}

/// Audio cache seen by the engine: cached heads start streams instantly and
/// completed downloads are handed back to be stored.
pub trait SourceCache: Send + Sync {
    /// The cached first bytes of `id`, only if they belong to the same file:
    /// the `ext` container and, when known, a stream of `total` bytes.
    fn head(&self, id: &str, ext: &str, total: Option<u64>) -> Option<Vec<u8>>;
    fn store_complete(&self, id: &str, ext: &str, bytes: Vec<u8>);
}

/// An audio output the user can pick.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone)]
pub struct EngineConfig {
    pub output: OutputTarget,
    /// Initial volume, 0–1 (perceptual curve applied internally).
    pub volume: f32,
    pub cache: Option<Arc<dyn SourceCache>>,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            output: OutputTarget::Device(None),
            volume: 0.8,
            cache: None,
        }
    }
}

/// Handle to the engine thread. Cheap to call from any thread; never blocks on audio.
pub struct AudioEngine {
    commands: Sender<Command>,
    shared: Arc<Shared>,
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
    }
}

impl AudioEngine {
    /// Starts the engine thread. The output device is opened on the first load.
    pub fn new(config: EngineConfig) -> Result<(Self, Receiver<EngineEvent>)> {
        let (cmd_tx, cmd_rx) = unbounded();
        let (ev_tx, ev_rx) = unbounded();
        let shared = Arc::new(Shared::default());
        shared.volume.store(gain::volume_curve(config.volume));
        let engine = Engine::new(config.output, shared.clone(), ev_tx, config.cache);
        std::thread::Builder::new()
            .name("sonora-audio-engine".into())
            .spawn(move || {
                let _priority = priority::raise_current_thread();
                engine.run(cmd_rx);
            })
            .map_err(|e| AudioError::Output(e.to_string()))?;
        Ok((
            Self {
                commands: cmd_tx,
                shared,
            },
            ev_rx,
        ))
    }

    fn send(&self, c: Command) {
        let _ = self.commands.send(c);
    }

    pub fn load(&self, item: PlayableItem, start_at: Duration, autoplay: bool) {
        // The old track stops at once; the new one starts as soon as it opens.
        self.shared.running.store(false, Ordering::Relaxed);
        self.send(Command::Load {
            item,
            start: start_at,
            autoplay,
        });
    }

    /// Prepares the track that follows the current one. With `crossfade` > 0
    /// the two overlap for that long; otherwise they join without a gap.
    pub fn preload_next(&self, item: PlayableItem, crossfade: Duration) {
        self.send(Command::PreloadNext { item, crossfade });
    }

    /// Forgets the preloaded track (the queue changed). `NearEnd` fires again.
    pub fn clear_next(&self) {
        self.send(Command::ClearNext);
    }

    /// 10-band EQ (dB, ±12) with preamp; `enabled = false` bypasses it.
    pub fn set_eq(&self, enabled: bool, bands: [f32; 10], preamp: f32) {
        self.send(Command::SetEq {
            enabled,
            bands,
            preamp,
        });
    }

    /// Playback speed 0.5–2.0 by resampling (pitch follows).
    pub fn set_speed(&self, speed: f32) {
        self.send(Command::SetSpeed(speed));
    }

    /// Segments of track `id` to jump over; replaces earlier ones. May arrive
    /// before the track is loaded or preloaded.
    pub fn set_skips(&self, id: impl Into<String>, skips: Vec<SkipSegment>) {
        self.send(Command::SetSkips {
            id: id.into(),
            skips,
        });
    }

    pub fn play(&self) {
        self.send(Command::Play);
    }

    /// Silences the output at once (the callback fades out in ~10 ms), even
    /// if the engine thread is busy; the engine then updates its state.
    pub fn pause(&self) {
        self.shared.running.store(false, Ordering::Relaxed);
        self.send(Command::Pause);
    }

    pub fn seek(&self, pos: Duration) {
        self.send(Command::Seek(pos));
    }

    pub fn stop(&self) {
        self.send(Command::Stop);
    }

    /// 0–1; applied by the callback with a 10 ms ramp (no clicks).
    pub fn set_volume(&self, v: f32) {
        self.shared.volume.store(gain::volume_curve(v));
    }

    /// Available output devices (`id` is what `set_output_device` takes).
    pub fn output_devices() -> Vec<OutputDevice> {
        use cpal::traits::{DeviceTrait, HostTrait};
        let host = cpal::default_host();
        let default_id = host
            .default_output_device()
            .and_then(|d| d.id().ok())
            .map(|id| id.to_string());
        let Ok(devices) = host.output_devices() else {
            return Vec::new();
        };
        devices
            .filter_map(|d| {
                let id = d.id().ok()?.to_string();
                let name = d
                    .description()
                    .map_or_else(|_| id.clone(), |desc| desc.name().to_owned());
                Some(OutputDevice {
                    is_default: default_id.as_deref() == Some(id.as_str()),
                    id,
                    name,
                })
            })
            .collect()
    }

    pub fn set_output_device(&self, id: Option<String>) {
        self.send(Command::SetDevice(id));
    }

    /// The system audio route changed (headphones connected or removed):
    /// reopen the output so the sound follows it.
    pub fn reopen_output(&self) {
        self.send(Command::ReopenOutput);
    }

    /// Starts or stops measuring output levels (costs a little in the callback).
    pub fn set_levels(&self, on: bool) {
        self.shared
            .levels_on
            .store(on, std::sync::atomic::Ordering::Relaxed);
        if !on {
            self.shared.take_levels();
        }
    }

    /// RMS per channel (0–1) since the last call; `(0, 0)` while paused.
    pub fn take_levels(&self) -> (f32, f32) {
        self.shared.take_levels()
    }

    /// Output underruns since start (diagnostics).
    pub fn underruns(&self) -> u64 {
        self.shared
            .underruns
            .load(std::sync::atomic::Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav_file(dir: &std::path::Path, seconds: f32) -> PathBuf {
        let p = dir.join("t.wav");
        std::fs::write(&p, decode::tests::ramp_wav(22_050, seconds, 2)).unwrap();
        p
    }

    fn next_matching(
        rx: &Receiver<EngineEvent>,
        timeout: Duration,
        f: impl Fn(&EngineEvent) -> bool,
    ) -> Vec<EngineEvent> {
        let deadline = std::time::Instant::now() + timeout;
        let mut seen = Vec::new();
        while let Ok(e) =
            rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
        {
            let hit = f(&e);
            seen.push(e);
            if hit {
                return seen;
            }
        }
        panic!("event not received; saw {seen:?}");
    }

    fn engine() -> (AudioEngine, Receiver<EngineEvent>) {
        AudioEngine::new(EngineConfig {
            output: OutputTarget::Null {
                rate: 48_000,
                channels: 2,
            },
            volume: 1.0,
            cache: None,
        })
        .unwrap()
    }

    fn item(path: PathBuf) -> PlayableItem {
        PlayableItem {
            id: "t1".into(),
            source: Source::File(path),
            gain_db: 0.0,
            duration_hint: None,
        }
    }

    #[test]
    fn plays_file_to_the_end_with_positions() {
        let dir = tempfile::tempdir().unwrap();
        let (eng, rx) = engine();
        eng.load(item(wav_file(dir.path(), 0.8)), Duration::ZERO, true);
        let events = next_matching(&rx, Duration::from_secs(5), |e| {
            matches!(e, EngineEvent::TrackEnded(_))
        });
        assert!(events.contains(&EngineEvent::TrackStarted("t1".into())));
        assert!(events.contains(&EngineEvent::StateChanged(PlaybackState::Playing)));
        let positions: Vec<u64> = events
            .iter()
            .filter_map(|e| match e {
                EngineEvent::Position { pos_ms, .. } => Some(*pos_ms),
                _ => None,
            })
            .collect();
        assert!(positions.len() >= 2, "{positions:?}");
        assert!(
            positions.windows(2).all(|w| w[0] <= w[1]),
            "monotonic: {positions:?}"
        );
        assert!(*positions.last().unwrap() >= 700, "{positions:?}");
    }

    #[test]
    fn pause_freezes_position_and_seek_jumps() {
        let dir = tempfile::tempdir().unwrap();
        let (eng, rx) = engine();
        eng.load(item(wav_file(dir.path(), 10.0)), Duration::ZERO, true);
        next_matching(
            &rx,
            Duration::from_secs(5),
            |e| matches!(e, EngineEvent::Position { pos_ms, .. } if *pos_ms >= 300),
        );
        eng.pause();
        let ev = next_matching(&rx, Duration::from_secs(2), |e| {
            matches!(e, EngineEvent::StateChanged(PlaybackState::Paused))
        });
        let _ = ev;
        std::thread::sleep(Duration::from_millis(400));
        eng.seek(Duration::from_millis(6_000));
        // Skip positions queued before the seek (e.g. the one reported on pause).
        let ev = next_matching(
            &rx,
            Duration::from_secs(2),
            |e| matches!(e, EngineEvent::Position { pos_ms, .. } if *pos_ms > 1_000),
        );
        let Some(EngineEvent::Position { pos_ms, dur_ms }) = ev.last() else {
            unreachable!()
        };
        assert!((5_800..=6_200).contains(pos_ms), "{pos_ms}");
        assert!((9_900..=10_100).contains(dur_ms), "{dur_ms}");
    }

    /// 16-bit PCM WAV with a constant value (any gap shows up as zeros).
    fn dc_wav(dir: &std::path::Path, name: &str, seconds: f32, value: i16) -> PathBuf {
        let (rate, channels) = (48_000u32, 2u16);
        let frames = (rate as f32 * seconds) as u32;
        let data_len = frames * u32::from(channels) * 2;
        let mut v = Vec::with_capacity(44 + data_len as usize);
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&(36 + data_len).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&channels.to_le_bytes());
        v.extend_from_slice(&rate.to_le_bytes());
        v.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
        v.extend_from_slice(&(channels * 2).to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&data_len.to_le_bytes());
        for _ in 0..frames * u32::from(channels) {
            v.extend_from_slice(&value.to_le_bytes());
        }
        let p = dir.join(name);
        std::fs::write(&p, v).unwrap();
        p
    }

    fn capture_engine() -> (
        AudioEngine,
        Receiver<EngineEvent>,
        Arc<std::sync::Mutex<Vec<f32>>>,
    ) {
        let sink = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (eng, rx) = AudioEngine::new(EngineConfig {
            output: OutputTarget::Capture {
                rate: 48_000,
                channels: 2,
                sink: sink.clone(),
            },
            volume: 1.0,
            cache: None,
        })
        .unwrap();
        (eng, rx, sink)
    }

    fn file_item(id: &str, path: PathBuf) -> PlayableItem {
        PlayableItem {
            id: id.into(),
            source: Source::File(path),
            gain_db: 0.0,
            duration_hint: None,
        }
    }

    /// Plays `a` then `b` (preloaded on `NearEnd`) and returns the captured
    /// samples between the first and last non-silent frame, plus the events.
    fn play_pair(a: PathBuf, b: PathBuf, crossfade: Duration) -> (Vec<f32>, Vec<EngineEvent>) {
        let (eng, rx, sink) = capture_engine();
        eng.load(file_item("a", a), Duration::ZERO, true);
        let mut events = next_matching(
            &rx,
            Duration::from_secs(5),
            |e| matches!(e, EngineEvent::NearEnd(id) if id == "a"),
        );
        eng.preload_next(file_item("b", b), crossfade);
        events.extend(next_matching(
            &rx,
            Duration::from_secs(10),
            |e| matches!(e, EngineEvent::TrackEnded(id) if id == "b"),
        ));
        std::thread::sleep(Duration::from_millis(50));
        let all = sink.lock().unwrap().clone();
        let first = all.iter().position(|s| *s != 0.0).unwrap();
        let last = all.iter().rposition(|s| *s != 0.0).unwrap();
        (all[first..=last].to_vec(), events)
    }

    #[test]
    fn skip_segments_are_jumped_with_a_fade() {
        let dir = tempfile::tempdir().unwrap();
        let a = dc_wav(dir.path(), "a.wav", 3.0, 8_000);
        let (eng, rx, sink) = capture_engine();
        let seg = |s: f64, e: f64| SkipSegment {
            start: Duration::from_secs_f64(s),
            end: Duration::from_secs_f64(e),
            category: "music_offtopic".into(),
        };
        // Arrives before the load; the last one is an outro (cuts the track).
        eng.set_skips("a", vec![seg(1.0, 1.8), seg(2.5, 3.0)]);
        eng.load(file_item("a", a), Duration::ZERO, true);
        let events = next_matching(
            &rx,
            Duration::from_secs(10),
            |e| matches!(e, EngineEvent::TrackEnded(id) if id == "a"),
        );
        std::thread::sleep(Duration::from_millis(50));
        let all = sink.lock().unwrap().clone();
        let first = all.iter().position(|s| *s != 0.0).unwrap();
        let last = all.iter().rposition(|s| *s != 0.0).unwrap();
        let audible = &all[first..=last];
        // 1.0 s + 0.7 s heard, no silence at the jump.
        let secs = audible.len() as f64 / 2.0 / 48_000.0;
        assert!((secs - 1.7).abs() < 0.02, "{secs} s {events:?}");
        assert!(audible.iter().all(|s| *s != 0.0));
        // Faded to near silence right before the jump, full level in between.
        let jump = 48_000 * 2;
        assert!(audible[jump - 2].abs() < 0.01, "{}", audible[jump - 2]);
        assert!(audible[jump / 2] > 0.2);
        let skipped: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                EngineEvent::SegmentSkipped { from_ms, to_ms, .. } => Some((*from_ms, *to_ms)),
                _ => None,
            })
            .collect();
        assert_eq!(skipped, [(1000, 1800), (2500, 3000)]);
        // Positions after the jump continue from the segment's end.
        assert!(events.iter().any(
            |e| matches!(e, EngineEvent::Position { pos_ms, .. } if (1800..2500).contains(pos_ms))
        ));
    }

    #[test]
    fn gapless_join_has_no_silent_samples() {
        let dir = tempfile::tempdir().unwrap();
        let a = dc_wav(dir.path(), "a.wav", 0.6, 8_000);
        let b = dc_wav(dir.path(), "b.wav", 0.6, 4_000);
        let (audible, events) = play_pair(a, b, Duration::ZERO);
        assert!(
            audible.iter().all(|s| *s != 0.0),
            "{} zero samples at the join",
            audible.iter().filter(|s| **s == 0.0).count()
        );
        // Both tracks, back to back: 1.2 s of audio (±15 ms for the start ramp).
        let secs = audible.len() as f64 / 2.0 / 48_000.0;
        assert!((secs - 1.2).abs() < 0.015, "{secs} s");
        assert!(events.contains(&EngineEvent::Transition {
            from: "a".into(),
            to: "b".into()
        }));
        assert!(events.contains(&EngineEvent::TrackStarted("b".into())));
        assert!(!events.contains(&EngineEvent::TrackEnded("a".into())));
    }

    #[test]
    fn crossfade_overlaps_the_tracks() {
        let dir = tempfile::tempdir().unwrap();
        // Longer than the ring buffer, so the fade starts after the next
        // track is open (as with real songs).
        let a = dc_wav(dir.path(), "a.wav", 3.0, 16_000);
        let b = dc_wav(dir.path(), "b.wav", 1.0, 8_000);
        let (audible, events) = play_pair(a, b, Duration::from_millis(400));
        // 3.0 + 1.0 − 0.4 s of overlap.
        let secs = audible.len() as f64 / 2.0 / 48_000.0;
        assert!((secs - 3.6).abs() < 0.02, "{secs} s");
        assert!(events.contains(&EngineEvent::Transition {
            from: "a".into(),
            to: "b".into()
        }));
        // Constant power: mid-fade both are at cos/sin(π/4) ≈ 0.707.
        let (va, vb) = (16_000.0 / 32_768.0, 8_000.0 / 32_768.0);
        let mid = (2.6 + 0.2) * 48_000.0 * 2.0;
        let s = audible[mid as usize];
        let expected = (va + vb) * std::f32::consts::FRAC_1_SQRT_2;
        assert!((s - expected).abs() < 0.01, "{s} vs {expected}");
    }

    #[test]
    fn double_speed_halves_the_duration_but_keeps_positions() {
        let dir = tempfile::tempdir().unwrap();
        let a = dc_wav(dir.path(), "a.wav", 1.0, 8_000);
        let (eng, rx, sink) = capture_engine();
        eng.set_speed(2.0);
        eng.load(file_item("a", a), Duration::ZERO, true);
        let events = next_matching(&rx, Duration::from_secs(5), |e| {
            matches!(e, EngineEvent::TrackEnded(_))
        });
        std::thread::sleep(Duration::from_millis(50));
        let all = sink.lock().unwrap().clone();
        let first = all.iter().position(|s| *s != 0.0).unwrap();
        let last = all.iter().rposition(|s| *s != 0.0).unwrap();
        let secs = (last - first) as f64 / 2.0 / 48_000.0;
        assert!((secs - 0.5).abs() < 0.03, "{secs} s");
        let last_pos = events
            .iter()
            .filter_map(|e| match e {
                EngineEvent::Position { pos_ms, .. } => Some(*pos_ms),
                _ => None,
            })
            .max()
            .unwrap();
        assert!(last_pos >= 950, "position reached {last_pos} ms");
    }

    #[test]
    fn missing_file_reports_error_and_stops() {
        let (eng, rx) = engine();
        eng.load(
            item(PathBuf::from("does/not/exist.m4a")),
            Duration::ZERO,
            true,
        );
        let ev = next_matching(&rx, Duration::from_secs(5), |e| {
            matches!(e, EngineEvent::Error { .. })
        });
        assert!(matches!(
            ev.last(),
            Some(EngineEvent::Error {
                recoverable: false,
                ..
            })
        ));
    }
}
