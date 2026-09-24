//! The engine thread: owns the decoder, resampler and output, reacts to
//! commands and emits events. Decoding runs ahead of playback into the ring
//! buffer; the device callback only copies from it.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};

use crate::decode::{Decoder, hint_for, remix};
use crate::gain::db_to_linear;
use crate::output::{Output, OutputTarget, Shared};
use crate::resample::StreamResampler;
use crate::source::{HttpRangeSource, open_file};
use crate::{AudioError, EngineEvent, PlayableItem, PlaybackState, Result, Source, SourceCache};

pub(crate) enum Command {
    Load {
        item: PlayableItem,
        start: Duration,
        autoplay: bool,
    },
    Play,
    Pause,
    Seek(Duration),
    Stop,
    SetDevice(Option<String>),
    Shutdown,
}

const POSITION_EVERY: Duration = Duration::from_millis(250);

/// Cache file extension for a stream MIME type.
fn ext_for_mime(mime: Option<&str>) -> &'static str {
    match mime.map(|m| m.split(';').next().unwrap_or(m).trim()) {
        Some("audio/webm") => "webm",
        Some("audio/mpeg") => "mp3",
        _ => "m4a",
    }
}

struct Current {
    id: String,
    decoder: Decoder,
    resampler: StreamResampler,
    gain: f32,
    eof: bool,
    duration: Option<Duration>,
    /// Position at `base_frames` (set on load and seek).
    base_pos: Duration,
    base_frames: u64,
    decoded: Vec<f32>,
    /// Converted samples not yet accepted by the ring buffer.
    carry: Vec<f32>,
    carry_at: usize,
}

pub(crate) struct Engine {
    target: OutputTarget,
    output: Option<Output>,
    shared: Arc<Shared>,
    events: Sender<EngineEvent>,
    current: Option<Current>,
    state: PlaybackState,
    http: Option<reqwest::blocking::Client>,
    last_position: Instant,
    cache: Option<Arc<dyn SourceCache>>,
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
            current: None,
            state: PlaybackState::Stopped,
            http: None,
            last_position: Instant::now(),
            cache,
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

    pub(crate) fn run(mut self, commands: Receiver<Command>) {
        loop {
            let busy = self.needs_data();
            let wait = if busy {
                Duration::ZERO
            } else if self.current.is_some() {
                Duration::from_millis(20)
            } else {
                Duration::MAX
            };
            let cmd = if wait == Duration::MAX {
                commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                commands.recv_timeout(wait)
            };
            match cmd {
                Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(c) => self.handle(c),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if self.shared.device_lost.swap(false, Ordering::Relaxed) {
                self.reopen_output();
            }
            if let Err(e) = self.fill() {
                let id = self.current.as_ref().map(|c| c.id.clone());
                self.error(id, &e);
                self.stop();
            }
            self.check_end();
            self.report_position(false);
        }
        self.shared.running.store(false, Ordering::Relaxed);
    }

    fn needs_data(&self) -> bool {
        let (Some(c), Some(out)) = (&self.current, &self.output) else {
            return false;
        };
        let pending = c.carry.len() - c.carry_at;
        !c.eof && pending == 0 && out.producer.slots() > out.producer.buffer().capacity() / 4
            || pending > 0 && out.producer.slots() > 0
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
            Command::Play => {
                if self.current.is_some() {
                    self.shared.running.store(true, Ordering::Relaxed);
                    self.set_state(PlaybackState::Playing);
                    self.report_position(true);
                }
            }
            Command::Pause => {
                if self.current.is_some() {
                    self.shared.running.store(false, Ordering::Relaxed);
                    self.set_state(PlaybackState::Paused);
                    self.report_position(true);
                }
            }
            Command::Seek(pos) => {
                if let Err(e) = self.seek(pos) {
                    let id = self.current.as_ref().map(|c| c.id.clone());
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
            Command::Shutdown => {}
        }
    }

    fn ensure_output(&mut self) -> Result<&Output> {
        if self.output.is_none() {
            self.output = Some(Output::open(&self.target, self.shared.clone())?);
        }
        self.output
            .as_ref()
            .ok_or_else(|| AudioError::Output("no output".into()))
    }

    fn open_source(
        &mut self,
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
                let client = match &self.http {
                    Some(c) => c.clone(),
                    None => {
                        let c = reqwest::blocking::Client::builder()
                            .connect_timeout(Duration::from_secs(5))
                            .build()
                            .map_err(|e| AudioError::Source(e.to_string()))?;
                        self.http = Some(c.clone());
                        c
                    }
                };
                let seed = self.cache.as_ref().and_then(|c| c.head(id));
                let hook = self.cache.clone().map(|cache| {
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

    fn load(&mut self, item: PlayableItem, start: Duration, autoplay: bool) -> Result<()> {
        self.set_state(PlaybackState::Loading);
        self.shared.running.store(false, Ordering::Relaxed);
        let out_rate = {
            let out = self.ensure_output()?;
            out.flush();
            out.rate
        };
        self.current = None;

        let (source, hint) = self.open_source(&item.id, &item.source)?;
        let mut decoder = Decoder::open(source, &hint)?;
        let base_pos = if start > Duration::ZERO {
            decoder.seek(start)?
        } else {
            Duration::ZERO
        };
        let resampler = StreamResampler::new(decoder.rate, out_rate, decoder.channels)?;
        let duration = decoder.duration.or(item.duration_hint);
        self.current = Some(Current {
            id: item.id.clone(),
            decoder,
            resampler,
            gain: db_to_linear(item.gain_db.clamp(-12.0, 12.0)),
            eof: false,
            duration,
            base_pos,
            base_frames: self.shared.frames_played.load(Ordering::Relaxed),
            decoded: Vec::with_capacity(8192),
            carry: Vec::with_capacity(16_384),
            carry_at: 0,
        });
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

    fn seek(&mut self, pos: Duration) -> Result<()> {
        let Some(out) = &self.output else {
            return Ok(());
        };
        let Some(c) = &mut self.current else {
            return Ok(());
        };
        out.flush();
        let pos = c.duration.map_or(pos, |d| pos.min(d));
        let at = c.decoder.seek(pos)?;
        c.resampler.reset();
        c.carry.clear();
        c.carry_at = 0;
        c.eof = false;
        c.base_pos = at;
        c.base_frames = self.shared.frames_played.load(Ordering::Relaxed);
        self.fill()?;
        self.report_position(true);
        Ok(())
    }

    fn stop(&mut self) {
        self.shared.running.store(false, Ordering::Relaxed);
        if let Some(out) = &self.output {
            out.flush();
        }
        self.current = None;
        self.set_state(PlaybackState::Stopped);
    }

    /// Decodes ahead until the ring buffer is full or the track ends.
    fn fill(&mut self) -> Result<()> {
        let (Some(out), Some(c)) = (&mut self.output, &mut self.current) else {
            return Ok(());
        };
        let out_channels = out.channels as usize;
        loop {
            // Push what's pending first.
            if c.carry_at < c.carry.len() {
                let free = out.producer.slots();
                let n = free.min(c.carry.len() - c.carry_at);
                if n == 0 {
                    return Ok(());
                }
                if let Ok(chunk) = out.producer.write_chunk_uninit(n) {
                    let written =
                        chunk.fill_from_iter(c.carry[c.carry_at..c.carry_at + n].iter().copied());
                    c.carry_at += written;
                }
                continue;
            }
            c.carry.clear();
            c.carry_at = 0;
            if c.eof {
                return Ok(());
            }
            // Keep decode bursts short so commands stay responsive.
            if out.producer.slots() < out.producer.buffer().capacity() / 8 {
                return Ok(());
            }
            c.decoded.clear();
            let mut converted = Vec::new();
            match c.decoder.next_block(&mut c.decoded).map_err(|e| {
                // I/O failures (expired URL, network) are recoverable by re-resolving.
                if matches!(e, AudioError::Decode(ref m) if m.contains("download failed") || m.contains("network")) {
                    AudioError::Source(e.to_string())
                } else {
                    e
                }
            })? {
                Some(_) => {
                    if c.gain != 1.0 {
                        for s in &mut c.decoded {
                            *s *= c.gain;
                        }
                    }
                    c.resampler.process(&c.decoded, &mut converted)?;
                }
                None => {
                    c.resampler.finish(&mut converted)?;
                    c.eof = true;
                }
            }
            if c.decoder.channels == out_channels {
                c.carry.extend_from_slice(&converted);
            } else {
                remix(&converted, c.decoder.channels, out_channels, &mut c.carry);
            }
        }
    }

    fn position(&self) -> Option<(Duration, Option<Duration>)> {
        let c = self.current.as_ref()?;
        let rate = self.output.as_ref()?.rate as f64;
        let played = self
            .shared
            .frames_played
            .load(Ordering::Relaxed)
            .saturating_sub(c.base_frames);
        let mut pos = c.base_pos + Duration::from_secs_f64(played as f64 / rate);
        if let Some(d) = c.duration {
            pos = pos.min(d);
        }
        Some((pos, c.duration))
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

    fn check_end(&mut self) {
        let ended = match (&self.current, &self.output) {
            (Some(c), Some(out)) => {
                c.eof && c.carry_at >= c.carry.len() && out.queued_frames() == 0
            }
            _ => false,
        };
        if ended {
            let id = self
                .current
                .as_ref()
                .map(|c| c.id.clone())
                .unwrap_or_default();
            self.report_position(true);
            self.shared.running.store(false, Ordering::Relaxed);
            self.current = None;
            self.emit(EngineEvent::TrackEnded(id));
            self.set_state(PlaybackState::Stopped);
        }
    }

    /// Reopens the output (device change) and resumes at the same position.
    fn reopen_output(&mut self) {
        let resume = self.position().map(|(p, _)| p);
        let was_running = self.shared.running.load(Ordering::Relaxed);
        self.shared.running.store(false, Ordering::Relaxed);
        self.output = None;
        match Output::open(&self.target, self.shared.clone()) {
            Ok(out) => {
                let rate = out.rate;
                self.output = Some(out);
                if let (Some(c), Some(pos)) = (&mut self.current, resume) {
                    match StreamResampler::new(c.decoder.rate, rate, c.decoder.channels) {
                        Ok(r) => c.resampler = r,
                        Err(e) => tracing::warn!("resampler after device change: {e}"),
                    }
                    if let Err(e) = self.seek(pos) {
                        tracing::warn!("resume after device change failed: {e}");
                    }
                }
                self.shared.running.store(was_running, Ordering::Relaxed);
                tracing::info!("audio output reopened");
            }
            Err(e) => {
                let id = self.current.as_ref().map(|c| c.id.clone());
                self.error(id, &e);
                self.stop();
            }
        }
    }
}
