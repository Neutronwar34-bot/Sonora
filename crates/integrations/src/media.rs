//! OS media session. `souvlaki` controls are not `Send` on every platform, so
//! they live on a dedicated thread that receives updates through a channel;
//! commands from the OS (media keys, the system widget) go to a callback.

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};

use crate::{Error, Result};

/// A request from the operating system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    /// Relative seek in milliseconds (negative = backwards).
    SeekBy(i64),
    /// Absolute position in milliseconds.
    SetPosition(u64),
}

/// Default step for "seek forward/backward" buttons without an amount.
const SEEK_STEP_MS: i64 = 10_000;

impl MediaCommand {
    fn from_event(e: MediaControlEvent) -> Option<Self> {
        Some(match e {
            MediaControlEvent::Play => Self::Play,
            MediaControlEvent::Pause => Self::Pause,
            MediaControlEvent::Toggle => Self::Toggle,
            MediaControlEvent::Next => Self::Next,
            MediaControlEvent::Previous => Self::Previous,
            MediaControlEvent::Stop => Self::Stop,
            MediaControlEvent::Seek(dir) => Self::SeekBy(match dir {
                SeekDirection::Forward => SEEK_STEP_MS,
                SeekDirection::Backward => -SEEK_STEP_MS,
            }),
            MediaControlEvent::SeekBy(dir, d) => {
                let ms = d.as_millis() as i64;
                Self::SeekBy(match dir {
                    SeekDirection::Forward => ms,
                    SeekDirection::Backward => -ms,
                })
            }
            MediaControlEvent::SetPosition(MediaPosition(p)) => {
                Self::SetPosition(p.as_millis() as u64)
            }
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    /// `file://` path of the cached cover, or an `https://` URL.
    pub cover_url: Option<String>,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Stopped,
    Paused,
    Playing,
}

enum Update {
    Metadata(Option<NowPlaying>),
    Playback(Status, Option<u64>),
    Quit,
}

/// Handle to the media session thread. Dropping it stops the session.
pub struct MediaSession {
    tx: Sender<Update>,
}

impl MediaSession {
    /// Starts the session. `hwnd` is the main window handle (required on
    /// Windows, ignored elsewhere). Commands arrive on `on_command`.
    pub fn start(
        hwnd: Option<usize>,
        on_command: impl Fn(MediaCommand) + Send + 'static,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::channel::<Update>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();
        std::thread::Builder::new()
            .name("sonora-media-session".into())
            .spawn(move || {
                let config = PlatformConfig {
                    dbus_name: "sonora",
                    display_name: "Sonora",
                    hwnd: hwnd.map(|h| h as *mut std::ffi::c_void),
                };
                let mut controls = match MediaControls::new(config) {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = ready_tx.send(Err(Error::Media(format!("{e:?}"))));
                        return;
                    }
                };
                if let Err(e) = controls.attach(move |event| {
                    if let Some(cmd) = MediaCommand::from_event(event) {
                        on_command(cmd);
                    }
                }) {
                    let _ = ready_tx.send(Err(Error::Media(format!("{e:?}"))));
                    return;
                }
                let _ = ready_tx.send(Ok(()));
                run(&mut controls, &rx);
                let _ = controls.detach();
            })
            .map_err(|e| Error::Media(e.to_string()))?;
        ready_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| Error::Media("media session did not start".into()))??;
        Ok(Self { tx })
    }

    /// Current track (or `None` to clear).
    pub fn set_now_playing(&self, now: Option<NowPlaying>) {
        let _ = self.tx.send(Update::Metadata(now));
    }

    pub fn set_status(&self, status: Status, position_ms: Option<u64>) {
        let _ = self.tx.send(Update::Playback(status, position_ms));
    }
}

impl Drop for MediaSession {
    fn drop(&mut self) {
        let _ = self.tx.send(Update::Quit);
    }
}

fn run(controls: &mut MediaControls, rx: &Receiver<Update>) {
    let mut last_meta: Option<Option<NowPlaying>> = None;
    while let Ok(update) = rx.recv() {
        let result = match update {
            Update::Metadata(now) => {
                if last_meta.as_ref() == Some(&now) {
                    continue;
                }
                let r = match &now {
                    Some(n) => controls.set_metadata(MediaMetadata {
                        title: Some(&n.title),
                        artist: Some(&n.artist),
                        album: n.album.as_deref(),
                        cover_url: n.cover_url.as_deref(),
                        duration: n.duration_ms.map(Duration::from_millis),
                    }),
                    None => controls.set_metadata(MediaMetadata::default()),
                };
                last_meta = Some(now);
                r
            }
            Update::Playback(status, pos) => {
                let progress = pos.map(|ms| MediaPosition(Duration::from_millis(ms)));
                controls.set_playback(match status {
                    Status::Playing => MediaPlayback::Playing { progress },
                    Status::Paused => MediaPlayback::Paused { progress },
                    Status::Stopped => MediaPlayback::Stopped,
                })
            }
            Update::Quit => return,
        };
        if let Err(e) = result {
            tracing::debug!("media session update failed: {e:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_os_events_to_commands() {
        assert_eq!(
            MediaCommand::from_event(MediaControlEvent::Toggle),
            Some(MediaCommand::Toggle)
        );
        assert_eq!(
            MediaCommand::from_event(MediaControlEvent::SeekBy(
                SeekDirection::Backward,
                Duration::from_secs(5)
            )),
            Some(MediaCommand::SeekBy(-5000))
        );
        assert_eq!(
            MediaCommand::from_event(MediaControlEvent::SetPosition(MediaPosition(
                Duration::from_millis(1234)
            ))),
            Some(MediaCommand::SetPosition(1234))
        );
        assert_eq!(MediaCommand::from_event(MediaControlEvent::Quit), None);
    }
}
