//! The engine thread: owns two decks (current and next), the resampler and the
//! output; reacts to commands and emits events. Decoding runs ahead of
//! playback into the ring buffer; the device callback only copies from it.
//!
//! Gapless: when the current deck runs out, the next deck's samples follow in
//! the same ring buffer with no gap. Crossfade: during the last N seconds both
//! decks are mixed with a constant-power (cos/sin) curve. Either way the
//! transition is announced when the device reaches it, not when it's decoded.
//!
//! Skip segments (SponsorBlock): the deck fades out just before a segment,
//! jumps over it and fades back in; the jump is announced when it's audible.

use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, select, unbounded};

use crate::decode::{Decoder, hint_for, remix};
use crate::gain::db_to_linear;
use crate::loudness::soft_limit;
use crate::output::{Output, OutputTarget, Shared};
use crate::resample::StreamResampler;
use crate::source::{HttpRangeSource, open_file};
use crate::{
    AudioError, EngineEvent, PlayableItem, PlaybackState, Result, SkipSegment, Source, SourceCache,
};

pub(crate) enum Command {
    Load {
        item: PlayableItem,
        start: Duration,
        autoplay: bool,
    },
    /// Prepare the track that follows the current one (gapless or crossfade).
    PreloadNext {
        item: PlayableItem,
        crossfade: Duration,
    },
    ClearNext,
    SetEq {
        enabled: bool,
        bands: [f32; 10],
        preamp: f32,
    },
    SetSpeed(f32),
    SetSkips {
        id: String,
        skips: Vec<SkipSegment>,
    },
    Play,
    Pause,
    Seek(Duration),
    Stop,
    SetDevice(Option<String>),
    /// The system's audio route changed (Bluetooth headphones connected or
    /// gone): reopen the same target so the sound follows the new device.
    ReopenOutput,
    Shutdown,
}

const POSITION_EVERY: Duration = Duration::from_millis(250);
/// Fade around a skipped segment.
const SKIP_FADE: Duration = Duration::from_millis(150);
/// A segment ending this close to the end of the track cuts the track there.
const TAIL: Duration = Duration::from_secs(1);
/// `NearEnd` fires this long before the current track ends.
pub(crate) const NEAR_END: Duration = Duration::from_secs(15);
/// Longest stretch of decoding before commands (pause, skip, seek) are read
/// again: a slow decoder must never make the controls wait.
const FILL_SLICE: Duration = Duration::from_millis(15);
/// While the audio route changes (Bluetooth connecting) opening the output
/// can fail for a moment: retry this often, for this long, before giving up.
const REOPEN_RETRY: Duration = Duration::from_millis(400);
const REOPEN_FOR: Duration = Duration::from_secs(12);
/// Silence while "playing" (audio queued, none consumed) that reopens the output.
const OUTPUT_STALL: Duration = Duration::from_millis(1500);
/// How often the system default output device is checked (PC).
const DEFAULT_DEVICE_EVERY: Duration = Duration::from_secs(2);

/// Cache file extension for a stream MIME type.
fn ext_for_mime(mime: Option<&str>) -> &'static str {
    match mime.map(|m| m.split(';').next().unwrap_or(m).trim()) {
        Some("audio/webm") => "webm",
        Some("audio/mpeg") => "mp3",
        _ => "m4a",
    }
}

/// One decoding pipeline: source → decoder → gain → resampler → remix, with
/// the converted samples waiting in `buf`.
pub(crate) struct Deck {
    id: String,
    decoder: Decoder,
    resampler: StreamResampler,
    gain: f32,
    eof: bool,
    duration: Option<Duration>,
    /// Track position of the first produced frame (after a start offset or seek).
    start_pos: Duration,
    /// Output frames produced since `start_pos`.
    produced: u64,
    out_channels: usize,
    out_rate: u32,
    /// Playback speed (1.0 = normal); pitch follows.
    speed: f64,
    scratch: Vec<f32>,
    buf: Vec<f32>,
    at: usize,
    /// Segments to jump over, sorted; `skip_at` is the next one to consider.
    skips: Vec<SkipSegment>,
    skip_at: usize,
    /// Output frames left of the fade-in after a jump.
    fade_in: u64,
    /// An intro skipped before the deck started (announced with the transition).
    intro_skipped: Option<SkipSegment>,
}

impl Deck {
    fn open(
        item: &PlayableItem,
        source: Box<dyn symphonia::core::io::MediaSource>,
        hint: &symphonia::core::formats::probe::Hint,
        start: Duration,
        out_rate: u32,
        out_channels: usize,
        speed: f64,
    ) -> Result<Self> {
        let mut decoder = Decoder::open(source, hint)?;
        let start_pos = if start > Duration::ZERO {
            decoder.seek(start)?
        } else {
            Duration::ZERO
        };
        let resampler =
            StreamResampler::with_speed(decoder.rate, out_rate, decoder.channels, speed)?;
        let duration = decoder.duration.or(item.duration_hint);
        Ok(Self {
            id: item.id.clone(),
            decoder,
            resampler,
            gain: db_to_linear(item.gain_db.clamp(-12.0, 12.0)),
            eof: false,
            duration,
            start_pos,
            produced: 0,
            out_channels,
            out_rate,
            speed,
            scratch: Vec::with_capacity(8192),
            buf: Vec::with_capacity(16_384),
            at: 0,
            skips: Vec::new(),
            skip_at: 0,
            fade_in: 0,
            intro_skipped: None,
        })
    }

    /// Track position of the next frame to be produced.
    fn write_pos(&self) -> Duration {
        self.start_pos
            + Duration::from_secs_f64(self.produced as f64 * self.speed / f64::from(self.out_rate))
    }

    /// Where the track ends for us: its duration, or the start of a segment
    /// that runs to the end (an outro).
    fn end(&self) -> Option<Duration> {
        let d = self.duration?;
        let cut = self
            .skips
            .last()
            .filter(|s| s.end + TAIL >= d)
            .map_or(d, |s| s.start);
        Some(cut.min(d))
    }

    fn is_tail(&self, s: &SkipSegment) -> bool {
        self.duration.is_some_and(|d| s.end + TAIL >= d)
    }

    fn set_skips(&mut self, skips: Vec<SkipSegment>) {
        self.skips = skips;
        let pos = self.write_pos();
        self.skip_at = self.skips.iter().take_while(|s| s.end <= pos).count();
    }

    /// Output frames until the next segment starts (0 = inside it now).
    fn frames_to_skip(&self) -> Option<u64> {
        let s = self.skips.get(self.skip_at)?;
        let ahead = s.start.saturating_sub(self.write_pos());
        Some((ahead.as_secs_f64() * f64::from(self.out_rate) / self.speed) as u64)
    }

    /// Fade-out before the next segment and fade-in after a jump, applied to
    /// the `n` samples about to be written.
    fn apply_skip_fades(&mut self, n: usize, to_skip: Option<u64>) {
        let ch = self.out_channels;
        let fade = (SKIP_FADE.as_secs_f64() * f64::from(self.out_rate)) as u64;
        let frames = &mut self.buf[self.at..self.at + n];
        for (f, frame) in frames.chunks_mut(ch).enumerate() {
            let f = f as u64;
            let mut g = 1.0f32;
            if let Some(to) = to_skip
                && to.saturating_sub(f) < fade
            {
                g *= to.saturating_sub(f) as f32 / fade as f32;
            }
            if self.fade_in > f {
                g *= 1.0 - (self.fade_in - f - 1) as f32 / fade as f32;
            }
            if g < 1.0 {
                for s in frame {
                    *s *= g;
                }
            }
        }
        self.fade_in = self.fade_in.saturating_sub((n / ch) as u64);
    }

    fn available(&self) -> usize {
        self.buf.len() - self.at
    }

    fn drained(&self) -> bool {
        self.eof && self.available() == 0
    }

    /// Output frames left until the end of the track, if its duration is known.
    fn remaining_frames(&self, rate: u32) -> Option<u64> {
        let d = self.end()?.checked_sub(self.start_pos)?;
        let total = (d.as_secs_f64() * f64::from(rate) / self.speed) as u64;
        Some(total.saturating_sub(self.produced))
    }

    /// Changes the speed from here on (the resampler is rebuilt).
    fn set_speed(&mut self, speed: f64) -> Result<()> {
        if (speed - self.speed).abs() < 1e-9 {
            return Ok(());
        }
        // Track position reached so far, so `remaining_frames` stays right.
        let played = self.produced as f64 * self.speed / f64::from(self.out_rate);
        self.start_pos += Duration::from_secs_f64(played);
        self.produced = 0;
        self.speed = speed;
        self.resampler = StreamResampler::with_speed(
            self.decoder.rate,
            self.out_rate,
            self.decoder.channels,
            speed,
        )?;
        Ok(())
    }

    /// Decodes one block into `buf` (or flushes the resampler at the end).
    fn decode_more(&mut self) -> Result<()> {
        if self.at > 0 && self.at == self.buf.len() {
            self.buf.clear();
            self.at = 0;
        }
        self.scratch.clear();
        let mut converted = Vec::new();
        let block = self.decoder.next_block(&mut self.scratch).map_err(|e| {
            // I/O failures (expired URL, network) are recoverable by re-resolving.
            if matches!(e, AudioError::Decode(ref m) if m.contains("download failed") || m.contains("network"))
            {
                AudioError::Source(e.to_string())
            } else {
                e
            }
        })?;
        match block {
            Some(_) => {
                if self.gain > 1.0 {
                    // Boosting quiet tracks: the soft limiter prevents clipping.
                    for s in &mut self.scratch {
                        *s = soft_limit(*s * self.gain);
                    }
                } else if self.gain != 1.0 {
                    for s in &mut self.scratch {
                        *s *= self.gain;
                    }
                }
                self.resampler.process(&self.scratch, &mut converted)?;
            }
            None => {
                self.resampler.finish(&mut converted)?;
                self.eof = true;
            }
        }
        if self.decoder.channels == self.out_channels {
            self.buf.extend_from_slice(&converted);
        } else {
            remix(
                &converted,
                self.decoder.channels,
                self.out_channels,
                &mut self.buf,
            );
        }
        Ok(())
    }

    /// Jumps to `pos`; returns where the decoder actually landed.
    fn seek(&mut self, pos: Duration) -> Result<Duration> {
        let pos = self.duration.map_or(pos, |d| pos.min(d));
        let at = self.decoder.seek(pos)?;
        self.resampler.reset();
        self.buf.clear();
        self.at = 0;
        self.eof = false;
        self.start_pos = at;
        self.produced = 0;
        self.fade_in = 0;
        self.skip_at = self.skips.iter().take_while(|s| s.end <= at).count();
        Ok(at)
    }
}

/// Something that happens when the device reaches a frame: a jump over a
/// segment (new clock for the audible track) and its event.
struct Scheduled {
    at: u64,
    timing: Option<Timing>,
    event: EngineEvent,
}

/// What the listener hears: the position clock of the audible track.
#[derive(Debug, Clone)]
struct Timing {
    id: String,
    base_pos: Duration,
    base_frames: u64,
    duration: Option<Duration>,
    speed: f64,
}

enum Wake {
    Command(Command),
    Opened(Box<Result<Deck>>),
    Shutdown,
    Idle,
}

/// A next deck being opened on a helper thread (HTTP opens can block).
struct Opening {
    id: String,
    crossfade: Duration,
    rx: Receiver<Result<Deck>>,
}

pub(crate) struct Engine {
    target: OutputTarget,
    output: Option<Output>,
    shared: Arc<Shared>,
    events: Sender<EngineEvent>,
    state: PlaybackState,
    http: Option<reqwest::blocking::Client>,
    last_position: Instant,
    cache: Option<Arc<dyn SourceCache>>,
    /// Deck feeding the ring buffer now.
    deck: Option<Deck>,
    /// Preloaded deck that follows `deck`.
    next: Option<Deck>,
    opening: Option<Opening>,
    /// Crossfade length for the upcoming transition (0 = gapless).
    fade_frames: u64,
    /// Frames already mixed while a crossfade is in progress.
    fading: Option<u64>,
    /// The audible track.
    playing: Option<Timing>,
    /// A transition written to the ring but not audible yet: (frames_played at
    /// which it becomes audible, timing of the new track).
    pending: Option<(u64, Timing)>,
    near_end_sent: bool,
    scheduled: Vec<Scheduled>,
    /// Skip segments that arrived before their deck was opened.
    early_skips: Vec<(String, Vec<SkipSegment>)>,
    mix: Vec<f32>,
    eq: crate::eq::Equalizer,
    speed: f64,
    /// Underruns already reported in the log.
    underruns_seen: u64,
    /// Late device callbacks already reported in the log.
    late_seen: u64,
    last_underrun_check: Instant,
    /// A failed reopen to try again: (next attempt, give up at, resume at).
    reopen_retry: Option<(Instant, Instant, Option<Duration>, bool)>,
    /// System default output device last seen, and when it was checked.
    default_device: Option<String>,
    default_checked: Instant,
    /// Output watchdog: frames played at the last check and since when.
    stall_frames: u64,
    stall_since: Instant,
}

impl Engine {
    pub(crate) fn new(
        target: OutputTarget,
        shared: Arc<Shared>,
        events: Sender<EngineEvent>,
        cache: Option<Arc<dyn SourceCache>>,
    ) -> Self {
        Self {
            target,
            output: None,
            shared,
            events,
            state: PlaybackState::Stopped,
            http: None,
            last_position: Instant::now(),
            cache,
            deck: None,
            next: None,
            opening: None,
            fade_frames: 0,
            fading: None,
            playing: None,
            pending: None,
            near_end_sent: false,
            scheduled: Vec::new(),
            early_skips: Vec::new(),
            mix: Vec::with_capacity(8192),
            eq: crate::eq::Equalizer::new(48_000, 2),
            speed: 1.0,
            underruns_seen: 0,
            late_seen: 0,
            last_underrun_check: Instant::now(),
            reopen_retry: None,
            default_device: None,
            default_checked: Instant::now(),
            stall_frames: 0,
            stall_since: Instant::now(),
        }
    }

    fn emit(&self, e: EngineEvent) {
        let _ = self.events.send(e);
    }

    fn set_state(&mut self, s: PlaybackState) {
        if self.state != s {
            self.state = s;
            self.emit(EngineEvent::StateChanged(s));
        }
    }

    fn error(&mut self, track: Option<String>, e: &AudioError) {
        tracing::warn!(?track, "audio error: {e}");
        self.emit(EngineEvent::Error {
            track_id: track,
            message: e.to_string(),
            recoverable: e.is_source(),
        });
    }

    /// Logs dropouts (the ring ran dry while playing) with the track and
    /// position, at most once a second, so stutter can be diagnosed later.
    fn log_underruns(&mut self) {
        if self.last_underrun_check.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_underrun_check = Instant::now();
        let total = self.shared.underruns.load(Ordering::Relaxed);
        if total > self.underruns_seen {
            let track = self.playing.as_ref().map(|t| t.id.clone());
            tracing::warn!(
                ?track,
                new = total - self.underruns_seen,
                total,
                "audio underrun (the decoder fell behind)"
            );
            self.underruns_seen = total;
        }
        let late = self.shared.late_callbacks.load(Ordering::Relaxed);
        if late > self.late_seen {
            let track = self.playing.as_ref().map(|t| t.id.clone());
            tracing::warn!(
                ?track,
                new = late - self.late_seen,
                total = late,
                "audio device thread was late (the system starved it)"
            );
            self.late_seen = late;
        }
    }

    fn frames_played(&self) -> u64 {
        self.shared.frames_played.load(Ordering::Relaxed)
    }

    pub(crate) fn run(mut self, commands: Receiver<Command>) {
        loop {
            let busy = self.needs_data();
            let wait = if busy {
                Duration::ZERO
            } else if self.reopen_retry.is_some() {
                REOPEN_RETRY / 2
            } else if self.deck.is_some() || self.opening.is_some() {
                Duration::from_millis(20)
            } else {
                Duration::MAX
            };
            match self.wait(&commands, wait) {
                Wake::Shutdown => break,
                Wake::Command(c) => self.handle(c),
                Wake::Opened(result) => self.on_opened(*result),
                Wake::Idle => {}
            }
            if self.shared.device_lost.swap(false, Ordering::Relaxed) {
                self.reopen_output();
            }
            if let Some((at, _, _, _)) = self.reopen_retry
                && Instant::now() >= at
            {
                self.retry_reopen();
            }
            self.follow_default_device();
            self.watch_output();
            if let Err(e) = self.fill() {
                let id = self.deck.as_ref().map(|c| c.id.clone());
                self.error(id, &e);
                self.stop();
            }
            self.advance();
            self.report_position(false);
            self.log_underruns();
        }
        self.shared.running.store(false, Ordering::Relaxed);
    }

    /// Waits for a command, the next deck finishing to open, or the timeout.
    fn wait(&self, commands: &Receiver<Command>, wait: Duration) -> Wake {
        let timeout = if wait == Duration::MAX {
            crossbeam_channel::never()
        } else {
            crossbeam_channel::after(wait)
        };
        let opening = self
            .opening
            .as_ref()
            .map_or_else(crossbeam_channel::never, |op| op.rx.clone());
        select! {
            recv(commands) -> c => match c {
                Ok(Command::Shutdown) | Err(_) => Wake::Shutdown,
                Ok(c) => Wake::Command(c),
            },
            recv(opening) -> r => match r {
                Ok(result) => Wake::Opened(Box::new(result)),
                Err(_) => Wake::Idle,
            },
            recv(timeout) -> _ => Wake::Idle,
        }
    }

    fn needs_data(&self) -> bool {
        let (Some(d), Some(out)) = (&self.deck, &self.output) else {
            return false;
        };
        let capacity = out.producer.buffer().capacity();
        let has_room = out.producer.slots() > capacity / 4;
        let can_produce = d.available() > 0
            || !d.eof
            || self
                .next
                .as_ref()
                .is_some_and(|n| n.available() > 0 || !n.eof);
        (has_room && can_produce) || (d.available() > 0 && out.producer.slots() > 0)
    }

    fn handle(&mut self, cmd: Command) {
        match cmd {
            Command::Load {
                item,
                start,
                autoplay,
            } => {
                let id = item.id.clone();
                if let Err(e) = self.load(item, start, autoplay) {
                    self.error(Some(id), &e);
                    self.stop();
                }
            }
            Command::PreloadNext { item, crossfade } => self.preload(item, crossfade),
            Command::ClearNext => self.clear_next(),
            Command::SetEq {
                enabled,
                bands,
                preamp,
            } => self.eq.set(enabled, bands, preamp),
            Command::SetSpeed(speed) => self.set_speed(f64::from(speed.clamp(0.5, 2.0))),
            Command::SetSkips { id, skips } => self.set_skips(id, skips),
            Command::Play => {
                if self.deck.is_some() {
                    self.shared.running.store(true, Ordering::Relaxed);
                    self.set_state(PlaybackState::Playing);
                    self.report_position(true);
                }
            }
            Command::Pause => {
                if self.deck.is_some() {
                    self.shared.running.store(false, Ordering::Relaxed);
                    self.set_state(PlaybackState::Paused);
                    self.report_position(true);
                }
            }
            Command::Seek(pos) => {
                if let Err(e) = self.seek(pos) {
                    let id = self.playing.as_ref().map(|c| c.id.clone());
                    self.error(id, &e);
                }
            }
            Command::Stop => self.stop(),
            Command::SetDevice(id) => {
                self.target = OutputTarget::Device(id);
                if self.output.is_some() {
                    self.reopen_output();
                }
            }
            Command::ReopenOutput => {
                if self.output.is_some() || self.reopen_retry.is_some() {
                    self.reopen_output();
                }
            }
            Command::Shutdown => {}
        }
    }

    fn ensure_output(&mut self) -> Result<&Output> {
        if self.output.is_none() {
            let out = Output::open(&self.target, self.shared.clone())?;
            self.eq.set_format(out.rate, out.channels as usize);
            self.output = Some(out);
        }
        self.output
            .as_ref()
            .ok_or_else(|| AudioError::Output("no output".into()))
    }

    fn http_client(&mut self) -> Result<reqwest::blocking::Client> {
        if let Some(c) = &self.http {
            return Ok(c.clone());
        }
        let builder = reqwest::blocking::Client::builder().connect_timeout(Duration::from_secs(5));
        // See `sonora_common::http::with_roots`.
        #[cfg(target_os = "android")]
        let builder = builder.tls_certs_only(sonora_common::http::root_certs());
        let c = builder
            .build()
            .map_err(|e| AudioError::Source(e.to_string()))?;
        self.http = Some(c.clone());
        Ok(c)
    }

    fn open_source(
        http: Option<reqwest::blocking::Client>,
        cache: Option<Arc<dyn SourceCache>>,
        id: &str,
        source: &Source,
    ) -> Result<(
        Box<dyn symphonia::core::io::MediaSource>,
        symphonia::core::formats::probe::Hint,
    )> {
        match source {
            Source::File(path) => {
                let ext = path.extension().and_then(|e| e.to_str());
                Ok((open_file(path)?, hint_for(None, ext)))
            }
            Source::Http {
                url,
                headers,
                content_length,
                mime,
            } => {
                let client = http.ok_or_else(|| AudioError::Source("no http client".into()))?;
                let seed = cache
                    .as_ref()
                    .and_then(|c| c.head(id, ext_for_mime(mime.as_deref()), *content_length));
                let hook = cache.map(|cache| {
                    let (id, ext) = (id.to_owned(), ext_for_mime(mime.as_deref()));
                    Box::new(move |bytes: Vec<u8>| cache.store_complete(&id, ext, bytes))
                        as crate::source::OnComplete
                });
                let src = HttpRangeSource::open_seeded(
                    client,
                    url,
                    headers,
                    *content_length,
                    seed,
                    hook,
                )?;
                Ok((Box::new(src), hint_for(mime.as_deref(), None)))
            }
        }
    }

    fn open_deck(&mut self, item: &PlayableItem, start: Duration) -> Result<Deck> {
        let (rate, channels) = {
            let out = self.ensure_output()?;
            (out.rate, out.channels as usize)
        };
        let http = match item.source {
            Source::Http { .. } => Some(self.http_client()?),
            Source::File(_) => None,
        };
        Self::open_with_retry(
            http,
            self.cache.clone(),
            item,
            start,
            rate,
            channels,
            self.speed,
        )
    }

    /// Opens a deck; a stream whose data can't be recognized is opened once
    /// more after a short wait and without the cached head (googlevideo
    /// sometimes answers a fresh URL with bytes that aren't the file, and a
    /// damaged cached head would fail the same way every time).
    fn open_with_retry(
        http: Option<reqwest::blocking::Client>,
        cache: Option<Arc<dyn SourceCache>>,
        item: &PlayableItem,
        start: Duration,
        rate: u32,
        channels: usize,
        speed: f64,
    ) -> Result<Deck> {
        let open = |cache: Option<Arc<dyn SourceCache>>| {
            Self::open_source(http.clone(), cache, &item.id, &item.source).and_then(
                |(source, hint)| Deck::open(item, source, &hint, start, rate, channels, speed),
            )
        };
        match open(cache) {
            Err(e) if matches!(item.source, Source::Http { .. }) && !e.is_source() => {
                tracing::warn!(id = item.id, "stream not recognized, retrying: {e}");
                std::thread::sleep(Duration::from_millis(300));
                open(None)
            }
            other => other,
        }
    }

    fn load(&mut self, item: PlayableItem, start: Duration, autoplay: bool) -> Result<()> {
        self.set_state(PlaybackState::Loading);
        // The old song fades out instead of being cut.
        self.ensure_output()?.flush_faded(false);
        self.deck = None;
        self.clear_next();
        self.pending = None;
        self.playing = None;
        self.scheduled.clear();

        let mut deck = self.open_deck(&item, start)?;
        if let Some(skips) = self.take_early_skips(&deck.id) {
            deck.set_skips(skips);
        }
        self.eq.reset();
        self.playing = Some(Timing {
            id: deck.id.clone(),
            base_pos: deck.start_pos,
            base_frames: self.frames_played(),
            duration: deck.duration,
            speed: deck.speed,
        });
        self.deck = Some(deck);
        self.near_end_sent = false;
        // Prime the ring before starting so the first callback has audio.
        self.fill()?;
        self.emit(EngineEvent::TrackStarted(item.id));
        self.shared.running.store(autoplay, Ordering::Relaxed);
        self.set_state(if autoplay {
            PlaybackState::Playing
        } else {
            PlaybackState::Paused
        });
        self.report_position(true);
        Ok(())
    }

    /// Opens the next deck on a helper thread so the ring keeps being fed.
    fn preload(&mut self, item: PlayableItem, crossfade: Duration) {
        if self.deck.is_none() {
            return;
        }
        let (rate, channels) = match self.ensure_output() {
            Ok(out) => (out.rate, out.channels as usize),
            Err(_) => return,
        };
        let http = match item.source {
            Source::Http { .. } => self.http_client().ok(),
            Source::File(_) => None,
        };
        let cache = self.cache.clone();
        let speed = self.speed;
        let (tx, rx) = unbounded();
        let id = item.id.clone();
        let spawned = std::thread::Builder::new()
            .name("sonora-audio-preload".into())
            .spawn(move || {
                let deck = Self::open_with_retry(
                    http,
                    cache,
                    &item,
                    Duration::ZERO,
                    rate,
                    channels,
                    speed,
                );
                let _ = tx.send(deck);
            });
        if spawned.is_ok() {
            self.next = None;
            self.opening = Some(Opening { id, crossfade, rx });
        }
    }

    fn on_opened(&mut self, result: Result<Deck>) {
        let Some(op) = self.opening.take() else {
            return;
        };
        match result {
            Ok(deck) => {
                let rate = self.output.as_ref().map_or(48_000, |o| o.rate);
                self.fade_frames = (op.crossfade.as_secs_f64() * f64::from(rate)) as u64;
                tracing::debug!(
                    id = op.id,
                    fade_frames = self.fade_frames,
                    "next deck ready"
                );
                let mut deck = deck;
                if let Some(skips) = self.take_early_skips(&deck.id) {
                    deck.set_skips(skips);
                    Self::skip_intro(&mut deck);
                }
                self.next = Some(deck);
            }
            // The track will just end; the player loads the next one normally.
            Err(e) => tracing::warn!(id = op.id, "cannot preload next track: {e}"),
        }
    }

    fn take_early_skips(&mut self, id: &str) -> Option<Vec<SkipSegment>> {
        let i = self.early_skips.iter().position(|(k, _)| k == id)?;
        Some(self.early_skips.remove(i).1)
    }

    fn set_skips(&mut self, id: String, mut skips: Vec<SkipSegment>) {
        skips.retain(|s| s.end > s.start);
        skips.sort_by_key(|s| s.start);
        let mut applied = false;
        if let Some(d) = self.deck.as_mut().filter(|d| d.id == id) {
            d.set_skips(skips.clone());
            applied = true;
        }
        let transition_written = self.pending.is_some() || self.fading.is_some();
        if let Some(n) = self.next.as_mut().filter(|n| n.id == id) {
            n.set_skips(skips.clone());
            if !transition_written {
                Self::skip_intro(n);
            }
            applied = true;
        }
        if !applied {
            self.early_skips.retain(|(k, _)| *k != id);
            self.early_skips.push((id, skips));
            if self.early_skips.len() > 4 {
                self.early_skips.remove(0);
            }
        }
    }

    /// A preloaded deck that starts inside a segment jumps before it's heard,
    /// so a crossfade doesn't bring the intro in.
    fn skip_intro(deck: &mut Deck) {
        if deck.produced > 0 || deck.frames_to_skip() != Some(0) {
            return;
        }
        let Some(s) = deck.skips.get(deck.skip_at).cloned() else {
            return;
        };
        if deck.is_tail(&s) {
            return;
        }
        match deck.seek(s.end) {
            Ok(_) => deck.intro_skipped = Some(s),
            Err(e) => tracing::warn!(id = deck.id, "cannot skip intro: {e}"),
        }
    }

    /// Drops the preloaded deck (queue changed). An audible transition stays.
    fn clear_next(&mut self) {
        self.opening = None;
        if let Some((_, t)) = &self.pending
            && self.fading.is_some()
            && self.next.as_ref().is_some_and(|n| n.id == t.id)
        {
            // Mid-crossfade and not audible yet: cancel it; the ring keeps the mix
            // already written, which fades back into the current deck.
            self.pending = None;
        }
        self.fading = None;
        self.next = None;
        self.near_end_sent = false;
    }

    fn seek(&mut self, pos: Duration) -> Result<()> {
        if self.output.is_none() || self.deck.is_none() {
            return Ok(());
        }
        if let Some(out) = &self.output {
            out.flush_faded(true);
        }
        // During a transition, seek the track the listener hears.
        let audible = self.playing.as_ref().map(|t| t.id.clone());
        if let Some(next) = self.next.take()
            && audible.as_deref() == Some(next.id.as_str())
        {
            self.deck = Some(next);
        }
        self.pending = None;
        self.fading = None;
        self.opening = None;
        self.near_end_sent = false;
        self.scheduled.clear();
        let Some(d) = &mut self.deck else {
            return Ok(());
        };
        let at = d.seek(pos)?;
        self.eq.reset();
        self.playing = Some(Timing {
            id: d.id.clone(),
            base_pos: at,
            base_frames: self.shared.frames_played.load(Ordering::Relaxed),
            duration: d.duration,
            speed: d.speed,
        });
        self.fill()?;
        self.report_position(true);
        Ok(())
    }

    fn set_speed(&mut self, speed: f64) {
        if (speed - self.speed).abs() < 1e-9 {
            return;
        }
        // Rebase the audible clock so the position stays continuous.
        if let Some((pos, _)) = self.position() {
            let now = self.frames_played();
            if let Some(t) = &mut self.playing {
                t.base_pos = pos;
                t.base_frames = now;
                t.speed = speed;
            }
        }
        self.speed = speed;
        for deck in [self.deck.as_mut(), self.next.as_mut()]
            .into_iter()
            .flatten()
        {
            if let Err(e) = deck.set_speed(speed) {
                tracing::warn!("cannot change speed: {e}");
            }
        }
        if let Some((_, t)) = &mut self.pending {
            t.speed = speed;
        }
    }

    fn stop(&mut self) {
        if let Some(out) = &self.output {
            out.flush_faded(false);
        }
        self.shared.running.store(false, Ordering::Relaxed);
        self.deck = None;
        self.next = None;
        self.opening = None;
        self.fading = None;
        self.pending = None;
        self.playing = None;
        self.scheduled.clear();
        self.set_state(PlaybackState::Stopped);
    }

    /// Schedules the switch to the next deck at the current write position.
    fn schedule_transition(&mut self) {
        let (Some(out), Some(next)) = (&self.output, &mut self.next) else {
            return;
        };
        let at = self.shared.frames_played.load(Ordering::Relaxed) + out.queued_frames() as u64;
        if let Some(s) = next.intro_skipped.take() {
            self.scheduled.push(Scheduled {
                at,
                timing: None,
                event: EngineEvent::SegmentSkipped {
                    track_id: next.id.clone(),
                    category: s.category,
                    from_ms: s.start.as_millis() as u64,
                    to_ms: s.end.as_millis() as u64,
                },
            });
        }
        self.pending = Some((
            at,
            Timing {
                id: next.id.clone(),
                base_pos: next.start_pos,
                base_frames: at,
                duration: next.duration,
                speed: next.speed,
            },
        ));
    }

    /// Writes `samples` to the ring; returns how many were accepted.
    fn push(out: &mut Output, samples: &[f32]) -> usize {
        let n = samples.len().min(out.producer.slots());
        if n == 0 {
            return 0;
        }
        match out.producer.write_chunk_uninit(n) {
            Ok(chunk) => chunk.fill_from_iter(samples[..n].iter().copied()),
            Err(_) => 0,
        }
    }

    /// Decodes ahead until the ring buffer is full or nothing is left.
    fn fill(&mut self) -> Result<()> {
        let Some(out) = &self.output else {
            return Ok(());
        };
        let (rate, ch) = (out.rate, out.channels as usize);
        let started = Instant::now();
        loop {
            // Yield to the command loop regularly (it calls `fill` again at once).
            if started.elapsed() >= FILL_SLICE {
                return Ok(());
            }
            let Some(out) = self.output.as_mut() else {
                return Ok(());
            };
            let free = out.producer.slots() / ch * ch;
            if free == 0 {
                return Ok(());
            }
            let capacity = out.producer.buffer().capacity();
            let Some(deck) = self.deck.as_mut() else {
                return Ok(());
            };

            // Start a crossfade when the current deck enters its last N seconds.
            if self.fading.is_none()
                && self.fade_frames > 0
                && self.next.is_some()
                && !deck.drained()
                && deck
                    .remaining_frames(rate)
                    .is_some_and(|r| r <= self.fade_frames)
            {
                self.fading = Some(0);
                self.schedule_transition();
                continue;
            }

            if let Some(done) = self.fading {
                let Some(next) = self.next.as_mut() else {
                    self.fading = None;
                    continue;
                };
                if next.available() == 0 && !next.eof {
                    if let Err(e) = next.decode_more() {
                        tracing::warn!(id = next.id, "next deck failed mid-fade: {e}");
                        self.next = None;
                        self.fading = None;
                        self.pending = None;
                    }
                    continue;
                }
                if deck.available() == 0 && !deck.eof {
                    if free < capacity / 8 {
                        return Ok(());
                    }
                    deck.decode_more()?;
                    continue;
                }
                let b = next.available();
                let a = if deck.drained() {
                    usize::MAX
                } else {
                    deck.available()
                };
                let left = (self.fade_frames.saturating_sub(done) as usize) * ch;
                let n = free.min(b).min(a).min(left.max(ch)) / ch * ch;
                if b == 0 || n == 0 {
                    // Next deck ended during the fade (very short track): finish now.
                    self.finish_fade();
                    continue;
                }
                self.mix.clear();
                let fade = self.fade_frames.max(1) as f32;
                for f in 0..n / ch {
                    let t = ((done + f as u64) as f32 / fade).min(1.0);
                    let (ga, gb) = ((t * FRAC_PI_2).cos(), (t * FRAC_PI_2).sin());
                    for c in 0..ch {
                        let i = f * ch + c;
                        let sa = if deck.drained() {
                            0.0
                        } else {
                            deck.buf[deck.at + i]
                        };
                        let sb = next.buf[next.at + i];
                        self.mix.push(sa * ga + sb * gb);
                    }
                }
                self.eq.process(&mut self.mix);
                let written = Self::push(out, &self.mix) / ch * ch;
                if !deck.drained() {
                    deck.at += written;
                    deck.produced += (written / ch) as u64;
                }
                next.at += written;
                next.produced += (written / ch) as u64;
                let done = done + (written / ch) as u64;
                self.fading = Some(done);
                if done >= self.fade_frames {
                    self.finish_fade();
                }
                continue;
            }

            let to_skip = deck.frames_to_skip();
            if to_skip == Some(0)
                && let Some(s) = deck.skips.get(deck.skip_at).cloned()
            {
                // Reached a segment: jump over it (or end here if it's an outro).
                deck.skip_at += 1;
                let at =
                    self.shared.frames_played.load(Ordering::Relaxed) + out.queued_frames() as u64;
                let timing = if deck.is_tail(&s) {
                    deck.buf.clear();
                    deck.at = 0;
                    deck.eof = true;
                    None
                } else {
                    let landed = deck.seek(s.end)?;
                    deck.fade_in = (SKIP_FADE.as_secs_f64() * f64::from(rate)) as u64;
                    Some(Timing {
                        id: deck.id.clone(),
                        base_pos: landed,
                        base_frames: at,
                        duration: deck.duration,
                        speed: deck.speed,
                    })
                };
                self.scheduled.push(Scheduled {
                    at,
                    timing,
                    event: EngineEvent::SegmentSkipped {
                        track_id: deck.id.clone(),
                        category: s.category,
                        from_ms: s.start.as_millis() as u64,
                        to_ms: s.end.as_millis() as u64,
                    },
                });
                continue;
            }

            if deck.available() > 0 {
                let mut n = free.min(deck.available()) / ch * ch;
                if let Some(to) = to_skip {
                    n = n.min(to as usize * ch);
                }
                deck.apply_skip_fades(n, to_skip);
                // n ≤ free slots, so everything processed here is written.
                self.eq.process(&mut deck.buf[deck.at..deck.at + n]);
                let written = Self::push(out, &deck.buf[deck.at..deck.at + n]) / ch * ch;
                deck.at += written;
                deck.produced += (written / ch) as u64;
                if written == 0 {
                    return Ok(());
                }
                continue;
            }
            if !deck.eof {
                // Keep decode bursts short so commands stay responsive.
                if out.producer.slots() < capacity / 8 {
                    return Ok(());
                }
                deck.decode_more()?;
                continue;
            }
            // Drained: gapless switch to the next deck, if one is ready.
            if self.next.is_some() {
                self.schedule_transition();
                self.deck = self.next.take();
                self.near_end_sent = false;
                continue;
            }
            return Ok(());
        }
    }

    fn finish_fade(&mut self) {
        self.fading = None;
        self.deck = self.next.take();
        self.near_end_sent = false;
    }

    fn position(&self) -> Option<(Duration, Option<Duration>)> {
        let t = self.playing.as_ref()?;
        let rate = self.output.as_ref()?.rate as f64;
        let played = self.frames_played().saturating_sub(t.base_frames);
        let mut pos = t.base_pos + Duration::from_secs_f64(played as f64 / rate * t.speed);
        if let Some(d) = t.duration {
            pos = pos.min(d);
        }
        Some((pos, t.duration))
    }

    fn report_position(&mut self, force: bool) {
        if !force
            && (self.state != PlaybackState::Playing
                || self.last_position.elapsed() < POSITION_EVERY)
        {
            return;
        }
        if let Some((pos, dur)) = self.position() {
            self.last_position = Instant::now();
            self.emit(EngineEvent::Position {
                pos_ms: pos.as_millis() as u64,
                dur_ms: dur.map_or(0, |d| d.as_millis() as u64),
            });
        }
    }

    /// Transitions that became audible, "near end" notices and the final end.
    fn advance(&mut self) {
        // A switch written earlier has reached the speakers.
        if let Some((at, _)) = &self.pending
            && self.frames_played() >= *at
            && let Some((_, timing)) = self.pending.take()
        {
            let from = self
                .playing
                .replace(timing.clone())
                .map(|t| t.id)
                .unwrap_or_default();
            self.emit(EngineEvent::Transition {
                from,
                to: timing.id.clone(),
            });
            self.emit(EngineEvent::TrackStarted(timing.id));
            self.report_position(true);
        }

        // Jumps over skipped segments that have reached the speakers.
        let now = self.frames_played();
        while let Some(i) = self.scheduled.iter().position(|s| now >= s.at) {
            let s = self.scheduled.remove(i);
            if let Some(t) = s.timing
                && self.playing.as_ref().is_some_and(|p| p.id == t.id)
            {
                self.playing = Some(t);
            }
            self.emit(s.event);
            self.report_position(true);
        }

        // Ask for the next track ~15 s before the end (once per deck).
        if !self.near_end_sent
            && self.next.is_none()
            && self.opening.is_none()
            && let (Some(d), Some(out)) = (&self.deck, &self.output)
        {
            let near_frames = (NEAR_END.as_secs_f64() * f64::from(out.rate)) as u64;
            if d.eof
                || d.remaining_frames(out.rate)
                    .is_some_and(|r| r <= near_frames)
            {
                self.near_end_sent = true;
                self.emit(EngineEvent::NearEnd(d.id.clone()));
            }
        }

        // Nothing left to play and the ring has run dry.
        let ended = match (&self.deck, &self.output) {
            (Some(d), Some(out)) => {
                d.drained()
                    && self.next.is_none()
                    && self.opening.is_none()
                    && self.pending.is_none()
                    && out.queued_frames() == 0
            }
            _ => false,
        };
        if ended {
            let id = self
                .playing
                .as_ref()
                .map(|t| t.id.clone())
                .unwrap_or_default();
            self.report_position(true);
            self.shared.running.store(false, Ordering::Relaxed);
            self.deck = None;
            self.playing = None;
            self.emit(EngineEvent::TrackEnded(id));
            self.set_state(PlaybackState::Stopped);
        }
    }

    /// Reopens the output (device change) and resumes at the same position.
    fn reopen_output(&mut self) {
        // A retry in progress keeps the position and play state it saved.
        let (resume, was_running) = match self.reopen_retry.take() {
            Some((_, _, resume, running)) => (resume, running),
            None => (
                self.position().map(|(p, _)| p),
                self.shared.running.load(Ordering::Relaxed),
            ),
        };
        self.shared.running.store(false, Ordering::Relaxed);
        self.output = None;
        self.open_and_resume(resume, was_running, Instant::now() + REOPEN_FOR);
    }

    /// Following the system default (no device picked): when it changes
    /// (Bluetooth headphones connected to the PC), the sound moves there.
    /// Android reports route changes through its media service instead.
    fn follow_default_device(&mut self) {
        if cfg!(target_os = "android")
            || !matches!(self.target, OutputTarget::Device(None))
            || self.output.is_none()
            || self.default_checked.elapsed() < DEFAULT_DEVICE_EVERY
        {
            return;
        }
        self.default_checked = Instant::now();
        let now = crate::output::default_device_id();
        match (&self.default_device, &now) {
            (Some(old), Some(new)) if old != new => {
                tracing::info!("default audio device changed: following it");
                self.default_device = now;
                self.reopen_output();
            }
            _ => self.default_device = now,
        }
    }

    /// A device that stopped asking for audio without reporting an error
    /// (Android: another app's video took the output) leaves the player
    /// "playing" in silence: if nothing was consumed for a while although
    /// audio is queued, the output is reopened.
    fn watch_output(&mut self) {
        let playing = self.shared.running.load(Ordering::Relaxed)
            && self.deck.is_some()
            && self.reopen_retry.is_none();
        let queued = self.output.as_ref().map_or(0, Output::queued_frames);
        let frames = self.frames_played();
        if !playing || queued == 0 || frames != self.stall_frames {
            self.stall_frames = frames;
            self.stall_since = Instant::now();
            return;
        }
        if self.stall_since.elapsed() >= OUTPUT_STALL {
            tracing::warn!("audio output stopped consuming: reopening it");
            self.stall_since = Instant::now();
            self.reopen_output();
        }
    }

    fn retry_reopen(&mut self) {
        let Some((_, give_up, resume, running)) = self.reopen_retry.take() else {
            return;
        };
        self.open_and_resume(resume, running, give_up);
    }

    fn open_and_resume(&mut self, resume: Option<Duration>, was_running: bool, give_up: Instant) {
        match Output::open(&self.target, self.shared.clone()) {
            Ok(out) => {
                let (rate, ch) = (out.rate, out.channels as usize);
                self.eq.set_format(rate, ch);
                self.output = Some(out);
                // A preloaded deck was built for the old device: rebuild on demand.
                self.clear_next();
                if let (Some(d), Some(pos)) = (&mut self.deck, resume) {
                    d.out_rate = rate;
                    match StreamResampler::with_speed(
                        d.decoder.rate,
                        rate,
                        d.decoder.channels,
                        d.speed,
                    ) {
                        Ok(r) => d.resampler = r,
                        Err(e) => tracing::warn!("resampler after device change: {e}"),
                    }
                    d.out_channels = ch;
                    if let Err(e) = self.seek(pos) {
                        tracing::warn!("resume after device change failed: {e}");
                    }
                }
                self.shared.running.store(was_running, Ordering::Relaxed);
                tracing::info!("audio output reopened");
            }
            // The new route (e.g. Bluetooth) is not ready yet: try again soon.
            Err(e) if Instant::now() < give_up => {
                tracing::debug!("audio output not ready, retrying: {e}");
                self.reopen_retry =
                    Some((Instant::now() + REOPEN_RETRY, give_up, resume, was_running));
            }
            Err(e) => {
                let id = self.playing.as_ref().map(|c| c.id.clone());
                self.error(id, &e);
                self.stop();
            }
        }
    }
}
