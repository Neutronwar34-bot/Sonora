//! Audio output: a ring buffer between the engine thread and the device callback.
//!
//! The callback only copies from the ring buffer, applies a click-free gain ramp
//! and counts frames. No allocations, locks or logging happen inside it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::gain::{AtomicF32, Ramp};
use crate::{AudioError, Result};

/// Ring buffer length between the engine and the callback. It absorbs a
/// slow decode burst, a disk stall or a busy CPU without dropouts (0.5 s
/// was not enough on a loaded 4-thread PC with an HDD); pause, seek and
/// volume don't wait for it (they act in the callback or flush). Only
/// equalizer changes are heard up to this late.
pub const RING_SECONDS: f32 = 1.5;

/// State shared with the real-time callback (atomics only).
#[derive(Debug)]
pub struct Shared {
    /// Linear user volume (already curved).
    pub volume: AtomicF32,
    /// When false the callback fades out and then stops consuming samples.
    pub running: AtomicBool,
    /// Frames delivered to the device while running.
    pub frames_played: AtomicU64,
    /// Engine bumps this to ask the callback to drop everything queued.
    pub flush_request: AtomicU64,
    /// Callback echoes the request once it has dropped the queue.
    pub flush_ack: AtomicU64,
    pub underruns: AtomicU64,
    /// Callbacks that came much later than the device period while playing:
    /// the device thread was starved (a glitch the ring can't prevent).
    pub late_callbacks: AtomicU64,
    /// Set by the stream error callback (device unplugged, format changed...).
    pub device_lost: AtomicBool,
    /// The callback faded out completely after `running` went false.
    pub silent: AtomicBool,
    /// Measure output levels (only while a theme shows them).
    pub levels_on: AtomicBool,
    /// Highest RMS per channel since the last read (see `take_levels`).
    pub level_l: AtomicF32,
    pub level_r: AtomicF32,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            volume: AtomicF32::new(1.0),
            running: AtomicBool::new(false),
            frames_played: AtomicU64::new(0),
            flush_request: AtomicU64::new(0),
            flush_ack: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            late_callbacks: AtomicU64::new(0),
            device_lost: AtomicBool::new(false),
            silent: AtomicBool::new(true),
            levels_on: AtomicBool::new(false),
            level_l: AtomicF32::new(0.0),
            level_r: AtomicF32::new(0.0),
        }
    }
}

impl Shared {
    /// Levels since the last call (RMS, 0–1), then starts over.
    pub fn take_levels(&self) -> (f32, f32) {
        let l = self.level_l.load();
        let r = self.level_r.load();
        self.level_l.store(0.0);
        self.level_r.store(0.0);
        (l, r)
    }

    /// Folds one block's RMS into the levels (keeps the loudest block).
    fn record_levels(&self, l: f32, r: f32) {
        if l > self.level_l.load() {
            self.level_l.store(l);
        }
        if r > self.level_r.load() {
            self.level_r.store(r);
        }
    }
}

/// Per-stream callback state (owned by the callback closure).
pub struct Renderer {
    consumer: Consumer<f32>,
    shared: Arc<Shared>,
    ramp: Ramp,
    channels: usize,
    seen_flush: u64,
    rate: u32,
    last_call: Option<std::time::Instant>,
    /// Per-frame gain step of transport fades (pause, resume, changes).
    fade_step: f32,
    /// Fading in after a pause or a new start (slow ramp until full volume).
    resuming: bool,
    was_running: bool,
}

impl Renderer {
    pub fn new(consumer: Consumer<f32>, shared: Arc<Shared>, rate: u32, channels: usize) -> Self {
        Self {
            consumer,
            shared,
            ramp: Ramp::new(rate),
            channels,
            seen_flush: 0,
            rate,
            last_call: None,
            fade_step: 1.0 / (crate::gain::TRANSPORT_FADE_SECONDS * rate.max(1) as f32),
            resuming: false,
            was_running: false,
        }
    }

    /// Counts a callback that arrived over three periods late while playing.
    fn check_lateness(&mut self, frames: usize) {
        let now = std::time::Instant::now();
        if let Some(prev) = self.last_call
            && self.shared.running.load(Ordering::Relaxed)
            && self.rate > 0
        {
            let period = std::time::Duration::from_secs_f64(frames as f64 / f64::from(self.rate));
            if now.duration_since(prev) > period * 3 + std::time::Duration::from_millis(5) {
                self.shared.late_callbacks.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.last_call = Some(now);
    }

    /// Fills `out` (interleaved f32). Real-time safe.
    pub fn render(&mut self, out: &mut [f32]) {
        self.check_lateness(out.len() / self.channels.max(1));
        let flush = self.shared.flush_request.load(Ordering::Acquire);
        if flush != self.seen_flush {
            let n = self.consumer.slots();
            if let Ok(chunk) = self.consumer.read_chunk(n) {
                chunk.commit_all();
            }
            self.seen_flush = flush;
            self.shared.flush_ack.store(flush, Ordering::Release);
        }

        let running = self.shared.running.load(Ordering::Relaxed);
        let target = if running {
            self.shared.volume.load()
        } else {
            0.0
        };
        if running && !self.was_running {
            self.resuming = true;
        }
        self.was_running = running;
        // Pause, resume and track changes fade slowly; volume moves quickly.
        let step = if !running || self.resuming {
            self.fade_step
        } else {
            0.0
        };
        // Fully faded out and paused: hold the queue so resume continues exactly.
        if !running && self.ramp.current() == 0.0 {
            self.shared.silent.store(true, Ordering::Release);
            out.fill(0.0);
            return;
        }
        self.shared.silent.store(false, Ordering::Relaxed);

        let ch = self.channels;
        let levels = self.shared.levels_on.load(Ordering::Relaxed);
        let (mut sum_l, mut sum_r) = (0.0f32, 0.0f32);
        let frames = out.len() / ch;
        let available = self.consumer.slots() / ch;
        let take = frames.min(available);
        let mut consumed = 0usize;
        if let Ok(chunk) = self.consumer.read_chunk(take * ch) {
            let (a, b) = chunk.as_slices();
            let mut src = a.iter().chain(b.iter());
            for frame in out[..take * ch].chunks_exact_mut(ch) {
                // Once a pause fade reaches silence, stop consuming: the rest stays queued.
                if !running && self.ramp.current() == 0.0 {
                    break;
                }
                let g = if step > 0.0 {
                    let g = self.ramp.next_by(target, step);
                    if running && g >= target {
                        self.resuming = false;
                    }
                    g
                } else {
                    self.ramp.next(target)
                };
                for (c, s) in frame.iter_mut().enumerate() {
                    let v = src.next().copied().unwrap_or(0.0);
                    // Levels are measured before the volume: meters show the music.
                    if levels && c < 2 {
                        if c == 0 {
                            sum_l += v * v;
                            if ch == 1 {
                                sum_r += v * v;
                            }
                        } else {
                            sum_r += v * v;
                        }
                    }
                    *s = v * g;
                }
                consumed += 1;
            }
            chunk.commit(consumed * ch);
        }
        out[consumed * ch..].fill(0.0);
        if levels && consumed > 0 {
            let n = consumed as f32;
            self.shared
                .record_levels((sum_l / n).sqrt(), (sum_r / n).sqrt());
        }
        if running && take < frames {
            self.shared.underruns.fetch_add(1, Ordering::Relaxed);
        }
        self.shared
            .frames_played
            .fetch_add(consumed as u64, Ordering::Relaxed);
    }
}

/// Where the audio goes.
#[derive(Debug, Clone)]
pub enum OutputTarget {
    /// A cpal device; `None` = system default.
    Device(Option<String>),
    /// No device: a thread consumes in real time (tests, headless).
    Null { rate: u32, channels: u16 },
    /// Like `Null`, but keeps every rendered sample (tests of joins and fades).
    Capture {
        rate: u32,
        channels: u16,
        sink: Arc<std::sync::Mutex<Vec<f32>>>,
    },
}

/// An open output. Dropping it stops the stream.
pub struct Output {
    pub producer: Producer<f32>,
    pub shared: Arc<Shared>,
    pub rate: u32,
    pub channels: u16,
    stop: Sender<()>,
}

impl Drop for Output {
    fn drop(&mut self) {
        let _ = self.stop.try_send(());
    }
}

impl Output {
    /// Opens `target`. `shared` is reused across reopenings so volume and
    /// counters survive a device change.
    pub fn open(target: &OutputTarget, shared: Arc<Shared>) -> Result<Self> {
        let (stop_tx, stop_rx) = bounded::<()>(1);
        let (ready_tx, ready_rx) = bounded::<Result<(u32, u16, Producer<f32>)>>(1);
        let target = target.clone();
        let thread_shared = shared.clone();
        std::thread::Builder::new()
            .name("sonora-audio-out".into())
            .spawn(move || {
                let _priority = crate::priority::raise_current_thread();
                run_output(target, thread_shared, ready_tx, stop_rx);
            })
            .map_err(|e| AudioError::Output(e.to_string()))?;
        let (rate, channels, producer) = ready_rx
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| AudioError::Output("output did not start".into()))??;
        Ok(Self {
            producer,
            shared,
            rate,
            channels,
            stop: stop_tx,
        })
    }

    /// Fades out (if playing), drops the queue, and plays on afterwards
    /// when `resume` (a seek) or stays stopped (a track change, stop).
    pub fn flush_faded(&self, resume: bool) {
        let was = self.shared.running.swap(false, Ordering::AcqRel);
        if was {
            let deadline = std::time::Instant::now()
                + Duration::from_secs_f32(crate::gain::TRANSPORT_FADE_SECONDS)
                + Duration::from_millis(40);
            while !self.shared.silent.load(Ordering::Acquire) {
                if std::time::Instant::now() > deadline {
                    break; // a stalled stream: cut instead of waiting
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        self.flush();
        if resume && was {
            self.shared.running.store(true, Ordering::Release);
        }
    }

    /// Asks the callback to drop queued audio and waits briefly for it.
    pub fn flush(&self) {
        let req = self.shared.flush_request.fetch_add(1, Ordering::AcqRel) + 1;
        let deadline = std::time::Instant::now() + Duration::from_millis(200);
        while self.shared.flush_ack.load(Ordering::Acquire) < req {
            if std::time::Instant::now() > deadline {
                break; // stream stalled; the queue is dropped on its next callback
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Queued frames not yet played.
    pub fn queued_frames(&self) -> usize {
        let capacity = self.producer.buffer().capacity();
        (capacity - self.producer.slots()) / self.channels as usize
    }
}

fn ring(rate: u32, channels: u16) -> (Producer<f32>, Consumer<f32>) {
    let len = (rate as f32 * RING_SECONDS) as usize * channels as usize;
    RingBuffer::new(len.max(4096))
}

/// Consumes the ring in real time without a device, optionally recording.
fn run_headless(
    rate: u32,
    channels: u16,
    sink: Option<Arc<std::sync::Mutex<Vec<f32>>>>,
    shared: Arc<Shared>,
    ready: Sender<Result<(u32, u16, Producer<f32>)>>,
    stop: Receiver<()>,
) {
    let (producer, consumer) = ring(rate, channels);
    let _ = ready.send(Ok((rate, channels, producer)));
    let mut renderer = Renderer::new(consumer, shared, rate, channels as usize);
    let period = Duration::from_millis(10);
    let mut buf = vec![0.0f32; (rate as usize / 100) * channels as usize];
    while stop.recv_timeout(period).is_err() {
        renderer.render(&mut buf);
        if let Some(sink) = &sink
            && let Ok(mut v) = sink.lock()
        {
            v.extend_from_slice(&buf);
        }
    }
}

fn run_output(
    target: OutputTarget,
    shared: Arc<Shared>,
    ready: Sender<Result<(u32, u16, Producer<f32>)>>,
    stop: Receiver<()>,
) {
    match target {
        OutputTarget::Null { rate, channels } => {
            run_headless(rate, channels, None, shared, ready, stop)
        }
        OutputTarget::Capture {
            rate,
            channels,
            sink,
        } => run_headless(rate, channels, Some(sink), shared, ready, stop),
        OutputTarget::Device(id) => match device::build(id.as_deref(), shared) {
            Ok((stream, rate, channels, producer)) => {
                let _ = ready.send(Ok((rate, channels, producer)));
                let _ = stop.recv();
                drop(stream);
            }
            Err(e) => {
                let _ = ready.send(Err(e));
            }
        },
    }
}

/// Id of the system's default output device (to notice it changed).
pub fn default_device_id() -> Option<String> {
    use cpal::traits::{DeviceTrait, HostTrait};
    cpal::default_host()
        .default_output_device()?
        .id()
        .ok()
        .map(|id| id.to_string())
}

mod device {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample};
    use rtrb::Producer;

    use super::{Renderer, Shared, ring};
    use crate::{AudioError, Result};

    fn stream_for<T>(
        device: &cpal::Device,
        config: cpal::StreamConfig,
        mut renderer: Renderer,
        shared: Arc<Shared>,
    ) -> Result<cpal::Stream>
    where
        T: SizedSample + FromSample<f32>,
    {
        // Scratch buffer sized once; the callback only grows it if the host
        // suddenly asks for a larger block (never in practice).
        let mut scratch = vec![0.0f32; 16_384];
        device
            .build_output_stream(
                config,
                move |data: &mut [T], _| {
                    if scratch.len() < data.len() {
                        scratch.resize(data.len(), 0.0);
                    }
                    let buf = &mut scratch[..data.len()];
                    renderer.render(buf);
                    for (d, s) in data.iter_mut().zip(buf.iter()) {
                        *d = T::from_sample(*s);
                    }
                },
                move |err| {
                    if loses_device(err.kind()) {
                        tracing::warn!("audio output error: {err}");
                        shared.device_lost.store(true, Ordering::Relaxed);
                    } else {
                        tracing::debug!("audio output notice: {err}");
                    }
                },
                None,
            )
            .map_err(|e| AudioError::Output(e.to_string()))
    }

    /// Whether an output error means the stream is gone (reopen it). An
    /// underrun or low latency refused (Android on Bluetooth) is only a
    /// notice: reopening for those looped forever and Bluetooth stayed
    /// silent while the song went on.
    pub(super) fn loses_device(kind: cpal::ErrorKind) -> bool {
        !matches!(
            kind,
            cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied
        )
    }

    pub fn build(
        id: Option<&str>,
        shared: Arc<Shared>,
    ) -> Result<(cpal::Stream, u32, u16, Producer<f32>)> {
        let host = cpal::default_host();
        let device = match id {
            Some(id) => host
                .output_devices()
                .map_err(|e| AudioError::Output(e.to_string()))?
                .find(|d| d.id().is_ok_and(|d_id| d_id.to_string() == id)),
            None => None,
        }
        .or_else(|| host.default_output_device())
        .ok_or_else(|| AudioError::Output("no output device".into()))?;
        let supported = device
            .default_output_config()
            .map_err(|e| AudioError::Output(e.to_string()))?;
        let format = supported.sample_format();
        let range = *supported.buffer_size();
        let base: cpal::StreamConfig = supported.into();
        // A device buffer of ~40 ms instead of the ~10 ms default: the device
        // thread may then be late by that much (a busy PC, a slow disk)
        // without an audible glitch. Falls back to the default if refused.
        // Android sizes its own buffers (Bluetooth needs bigger ones).
        let fixed = (!cfg!(target_os = "android"))
            .then(|| cpal::BufferSize::Fixed(device_buffer_frames(base.sample_rate, &range)));
        let attempts = [fixed, Some(cpal::BufferSize::Default)];
        let mut last = None;
        for buffer in attempts.into_iter().flatten() {
            let mut config = base;
            config.buffer_size = buffer;
            let (rate, channels) = (config.sample_rate, config.channels);
            let (producer, consumer) = ring(rate, channels);
            let renderer = Renderer::new(consumer, shared.clone(), rate, channels as usize);
            let built = match format {
                SampleFormat::F32 => stream_for::<f32>(&device, config, renderer, shared.clone()),
                SampleFormat::I16 => stream_for::<i16>(&device, config, renderer, shared.clone()),
                SampleFormat::I32 => stream_for::<i32>(&device, config, renderer, shared.clone()),
                SampleFormat::U16 => stream_for::<u16>(&device, config, renderer, shared.clone()),
                other => {
                    return Err(AudioError::Output(format!(
                        "unsupported sample format {other}"
                    )));
                }
            };
            let started = built.and_then(|stream| {
                stream
                    .play()
                    .map_err(|e| AudioError::Output(e.to_string()))
                    .map(|()| stream)
            });
            match started {
                Ok(stream) => {
                    tracing::info!(?buffer, rate, "audio output opened");
                    return Ok((stream, rate, channels, producer));
                }
                Err(e) => {
                    tracing::warn!(?buffer, "audio output refused this buffer: {e}");
                    last = Some(e);
                }
            }
        }
        Err(last.unwrap_or_else(|| AudioError::Output("no output configuration".into())))
    }

    /// ~40 ms of frames, within what the device supports.
    fn device_buffer_frames(rate: u32, range: &cpal::SupportedBufferSize) -> u32 {
        let wanted = (rate / 25).max(256);
        match range {
            cpal::SupportedBufferSize::Range { min, max } => wanted.clamp(*min, (*max).max(*min)),
            cpal::SupportedBufferSize::Unknown => wanted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_errors_reopen_the_output() {
        use super::device::loses_device;
        assert!(!loses_device(cpal::ErrorKind::Xrun));
        assert!(!loses_device(cpal::ErrorKind::RealtimeDenied));
        assert!(loses_device(cpal::ErrorKind::DeviceNotAvailable));
        assert!(loses_device(cpal::ErrorKind::StreamInvalidated));
    }

    fn setup(cap: usize) -> (Producer<f32>, Renderer, Arc<Shared>) {
        let (p, c) = RingBuffer::new(cap);
        let shared = Arc::new(Shared::default());
        let r = Renderer::new(c, shared.clone(), 1000, 1);
        (p, r, shared)
    }

    #[test]
    fn plays_with_fade_in_and_counts_frames() {
        let (mut p, mut r, shared) = setup(400);
        for _ in 0..300 {
            p.push(1.0).unwrap();
        }
        shared.running.store(true, Ordering::Relaxed);
        let mut out = [0.0f32; 200];
        r.render(&mut out);
        // Transport fade: 120 ms at 1 kHz = 120 frames, smooth from silence.
        assert!(out[0] > 0.0 && out[0] < 0.02);
        assert!((out[59] - 0.5).abs() < 0.02);
        assert!((out[119] - 1.0).abs() < 1e-6);
        assert!((out[199] - 1.0).abs() < 1e-6);
        assert_eq!(shared.frames_played.load(Ordering::Relaxed), 200);
    }

    #[test]
    fn pause_fades_then_holds_queue() {
        let (mut p, mut r, shared) = setup(400);
        for _ in 0..400 {
            p.push(1.0).unwrap();
        }
        shared.running.store(true, Ordering::Relaxed);
        let mut out = [0.0f32; 200];
        r.render(&mut out);
        shared.running.store(false, Ordering::Relaxed);
        r.render(&mut out);
        // Fades out over 120 frames, never jumping to zero, then stops consuming.
        assert!(out[0] > 0.95);
        assert!((out[59] - 0.5).abs() < 0.02);
        assert_eq!(out[199], 0.0);
        let played = shared.frames_played.load(Ordering::Relaxed);
        // 200 playing + 120 fading (± one frame of float rounding).
        assert!((320..=321).contains(&played), "played {played}");
        r.render(&mut out);
        assert!(shared.silent.load(Ordering::Relaxed));
        assert_eq!(
            shared.frames_played.load(Ordering::Relaxed),
            played,
            "held while paused"
        );
        assert_eq!(p.slots(), 400 - (400 - played as usize));
    }

    #[test]
    fn volume_changes_stay_quick_while_playing() {
        let (mut p, mut r, shared) = setup(400);
        for _ in 0..400 {
            p.push(1.0).unwrap();
        }
        shared.running.store(true, Ordering::Relaxed);
        let mut out = [0.0f32; 200];
        r.render(&mut out);
        shared.volume.store(0.5);
        let mut out = [0.0f32; 20];
        r.render(&mut out);
        // The 10 ms volume ramp, not the 120 ms transport fade.
        assert!((out[10] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn flush_drops_queue_and_acks() {
        let (mut p, mut r, shared) = setup(100);
        for _ in 0..40 {
            p.push(1.0).unwrap();
        }
        shared.flush_request.store(1, Ordering::Release);
        let mut out = [0.0f32; 10];
        r.render(&mut out);
        assert_eq!(shared.flush_ack.load(Ordering::Acquire), 1);
        assert_eq!(p.slots(), 100);
    }

    #[test]
    fn underrun_is_counted_and_silent() {
        let (mut p, mut r, shared) = setup(100);
        p.push(0.5).unwrap();
        shared.running.store(true, Ordering::Relaxed);
        let mut out = [1.0f32; 10];
        r.render(&mut out);
        assert!(out[1..].iter().all(|s| *s == 0.0));
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn levels_only_when_asked_and_reset_on_read() {
        let (p, c) = RingBuffer::new(400);
        let shared = Arc::new(Shared::default());
        let mut r = Renderer::new(c, shared.clone(), 1000, 2);
        let mut p = p;
        for _ in 0..100 {
            p.push(0.5).unwrap(); // left
            p.push(0.0).unwrap(); // right
        }
        shared.running.store(true, Ordering::Relaxed);
        let mut out = [0.0f32; 80];
        r.render(&mut out);
        assert_eq!(shared.take_levels(), (0.0, 0.0), "off by default");

        shared.levels_on.store(true, Ordering::Relaxed);
        r.render(&mut out);
        let (l, rr) = shared.take_levels();
        assert!((l - 0.5).abs() < 0.01, "steady 0.5 → RMS 0.5, got {l}");
        assert_eq!(rr, 0.0);
        assert_eq!(shared.take_levels(), (0.0, 0.0), "reading starts over");
    }
}
