//! What is playing in Spotify, a browser and so on, through Windows' media transport controls.

use crate::platform::icon;
use egui::ColorImage;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

const POLL: Duration = Duration::from_secs(1);
const RESUME_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// The playing app: an exe path for desktop apps.
    pub app: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaCommand {
    TogglePlayPause,
    Next,
    Previous,
    /// Start playback as soon as this just-launched exe offers a session.
    Resume(String),
}

pub struct Media(Sender<MediaCommand>);

impl Media {
    /// `changed` gets the new state, plus the app's icon whenever the app itself changes.
    pub fn start(changed: impl Fn(Option<NowPlaying>, Option<ColorImage>) + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("media".into()).spawn(move || {
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
            }
            // Without transport controls on this Windows build the widget simply never shows.
            let Ok(manager) = Manager::RequestAsync().and_then(|request| request.join()) else { return };
            let mut current: Option<NowPlaying> = None;
            let mut resume: Option<(String, Instant)> = None;
            loop {
                let command = match rx.recv_timeout(if resume.is_some() { POLL / 2 } else { POLL }) {
                    Ok(command) => Some(command),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                let session = manager.GetCurrentSession().ok();
                if let Some(MediaCommand::Resume(exe)) = command {
                    resume = Some((exe, Instant::now() + RESUME_TIMEOUT));
                } else if let (Some(command), Some(session)) = (command, &session) {
                    let _ = send(session, &command);
                }
                let state = session.as_ref().and_then(|s| read(s).ok());
                if let Some((exe, deadline)) = &resume {
                    let ready = state.as_ref().is_some_and(|s| s.app.eq_ignore_ascii_case(exe));
                    if ready {
                        let _ = session.as_ref().map(|s| s.TryPlayAsync().and_then(|r| r.join()));
                    }
                    if ready || Instant::now() > *deadline {
                        resume = None;
                    }
                }
                if state != current {
                    let app = |s: &Option<NowPlaying>| s.as_ref().map(|s| s.app.clone());
                    let new_icon = (app(&state) != app(&current)).then(|| icon::extract(&app(&state)?)).flatten();
                    changed(state.clone(), new_icon);
                    current = state;
                }
            }
        });
        Self(tx)
    }

    pub fn send(&self, command: MediaCommand) {
        let _ = self.0.send(command);
    }
}

fn read(session: &Session) -> windows::core::Result<NowPlaying> {
    let properties = session.TryGetMediaPropertiesAsync()?.join()?;
    Ok(NowPlaying {
        title: properties.Title()?.to_string(),
        artist: properties.Artist()?.to_string(),
        playing: session.GetPlaybackInfo()?.PlaybackStatus()? == Status::Playing,
        app: session.SourceAppUserModelId()?.to_string(),
    })
}

fn send(session: &Session, command: &MediaCommand) -> windows::core::Result<bool> {
    match command {
        MediaCommand::TogglePlayPause => session.TryTogglePlayPauseAsync()?.join(),
        MediaCommand::Next => session.TrySkipNextAsync()?.join(),
        MediaCommand::Previous => session.TrySkipPreviousAsync()?.join(),
        MediaCommand::Resume(_) => Ok(false),
    }
}
