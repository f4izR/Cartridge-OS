//! What is playing in Spotify, a browser and so on, through Windows' media transport controls. Spotify
//! comes first whenever it is open.

use super::artwork_cache;
use crate::platform::icon;
use egui::ColorImage;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Media::MediaPlaybackAutoRepeatMode as RepeatMode;
use windows::Storage::Streams::DataReader;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

const POLL: Duration = Duration::from_secs(1);
const RESUME_TIMEOUT: Duration = Duration::from_secs(20);
/// Players announce a new track a moment before its cover, so it is looked for this many times.
const COVER_TRIES: u32 = 6;
const COVER_SIZE: u32 = 240;
const MAX_COVER_BYTES: u64 = 16 * 1024 * 1024;
/// Windows counts time in 100 ns steps, dates from the year 1601.
pub const TICKS: i64 = 10_000_000;
const UNIX_EPOCH_TICKS: i64 = 11_644_473_600 * TICKS;

#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// The playing app: an exe path or name for desktop apps, a package id for Store ones.
    pub app: String,
    /// `None` where the app has no such button.
    pub shuffle: Option<bool>,
    pub repeat: Option<Repeat>,
    pub timeline: Option<Timeline>,
}

impl NowPlaying {
    pub fn is_spotify(&self) -> bool {
        is_spotify(&self.app)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Off,
    Track,
    All,
}

impl Repeat {
    /// The order Spotify's own button goes through.
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::Track,
            Self::Track => Self::Off,
        }
    }
}

/// Where in the track it was at some moment, all in ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeline {
    pub end: i64,
    pub can_seek: bool,
    position: i64,
    at: i64,
}

impl Timeline {
    pub fn position(&self, playing: bool) -> i64 {
        self.position_at(now_ticks(), playing)
    }

    fn position_at(&self, now: i64, playing: bool) -> i64 {
        let since = if playing { (now - self.at).max(0) } else { 0 };
        (self.position + since).clamp(0, self.end)
    }
}

fn now_ticks() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    UNIX_EPOCH_TICKS + (since.as_nanos() / 100) as i64
}

pub fn is_spotify(app: &str) -> bool {
    app.to_ascii_lowercase().contains("spotify")
}

pub enum Event {
    /// The new state, plus the app's icon whenever the app itself changes.
    Playing(Option<NowPlaying>, Option<ColorImage>),
    /// The track's cover, once it is known.
    Cover(Option<ColorImage>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaCommand {
    TogglePlayPause,
    Next,
    Previous,
    Shuffle(bool),
    Repeat(Repeat),
    /// To this many ticks into the track.
    Seek(i64),
    /// Start playback as soon as this just-launched exe offers a session.
    Resume(String),
}

pub struct Media(Sender<MediaCommand>);

impl Media {
    pub fn start(changed: impl Fn(Event) + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("media".into()).spawn(move || {
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED);
            }
            // Without transport controls on this Windows build the widget simply never shows.
            let Ok(manager) = Manager::RequestAsync().and_then(|request| request.join()) else { return };
            let mut current: Option<NowPlaying> = None;
            let mut resume: Option<(String, Instant)> = None;
            let mut cover: Option<u64> = None;
            let mut cover_tries = 0;
            loop {
                let command = match rx.recv_timeout(if resume.is_some() { POLL / 2 } else { POLL }) {
                    Ok(command) => Some(command),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                let session = pick_session(&manager);
                if let Some(MediaCommand::Resume(exe)) = command {
                    resume = Some((exe, Instant::now() + RESUME_TIMEOUT));
                } else if let (Some(command), Some(session)) = (command, &session) {
                    let _ = send(session, &command);
                }
                let state = session.as_ref().and_then(|s| read(s).ok());
                if let Some((exe, deadline)) = &resume {
                    let ready = state.as_ref().is_some_and(|s| s.app.eq_ignore_ascii_case(exe) || (s.is_spotify() && is_spotify(exe)));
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
                    let track = |s: &Option<NowPlaying>| s.as_ref().map(|s| (s.app.clone(), s.title.clone(), s.artist.clone()));
                    if track(&state) != track(&current) {
                        cover_tries = COVER_TRIES;
                    }
                    changed(Event::Playing(state.clone(), new_icon));
                    current = state;
                }
                if cover_tries > 0 {
                    cover_tries -= 1;
                    let bytes = session.as_ref().and_then(|s| read_cover(s).ok());
                    let found = bytes.as_ref().map(|bytes| {
                        let mut hasher = DefaultHasher::new();
                        bytes.hash(&mut hasher);
                        hasher.finish()
                    });
                    // Until the last try, the old cover may only be waiting for the new one.
                    if found != cover && (found.is_some() || cover_tries == 0 || session.is_none()) {
                        cover = found;
                        changed(Event::Cover(bytes.and_then(|b| artwork_cache::square(&b, COVER_SIZE))));
                    }
                }
            }
        });
        Self(tx)
    }

    pub fn send(&self, command: MediaCommand) {
        let _ = self.0.send(command);
    }
}

/// Spotify if it is open, or else whatever Windows considers current.
fn pick_session(manager: &Manager) -> Option<Session> {
    let spotify = manager.GetSessions().ok().and_then(|sessions| {
        sessions.into_iter().find(|s| s.SourceAppUserModelId().is_ok_and(|app| is_spotify(&app.to_string())))
    });
    spotify.or_else(|| manager.GetCurrentSession().ok())
}

fn read_cover(session: &Session) -> windows::core::Result<Vec<u8>> {
    let stream = session.TryGetMediaPropertiesAsync()?.join()?.Thumbnail()?.OpenReadAsync()?.join()?;
    let size = stream.Size()?.min(MAX_COVER_BYTES) as u32;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0)?)?;
    let mut bytes = vec![0; reader.LoadAsync(size)?.join()? as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

fn read_timeline(session: &Session, can_seek: bool) -> windows::core::Result<Timeline> {
    let timeline = session.GetTimelineProperties()?;
    Ok(Timeline {
        end: timeline.EndTime()?.Duration,
        can_seek,
        position: timeline.Position()?.Duration,
        at: timeline.LastUpdatedTime()?.UniversalTime,
    })
}

fn read(session: &Session) -> windows::core::Result<NowPlaying> {
    let properties = session.TryGetMediaPropertiesAsync()?.join()?;
    let playback = session.GetPlaybackInfo()?;
    let controls = playback.Controls()?;
    let has = |enabled: windows::core::Result<bool>| enabled.unwrap_or(false);
    let shuffle = has(controls.IsShuffleEnabled()).then(|| playback.IsShuffleActive().and_then(|s| s.Value()).unwrap_or(false));
    let repeat = has(controls.IsRepeatEnabled()).then(|| match playback.AutoRepeatMode().and_then(|r| r.Value()) {
        Ok(RepeatMode::Track) => Repeat::Track,
        Ok(RepeatMode::List) => Repeat::All,
        _ => Repeat::Off,
    });
    Ok(NowPlaying {
        title: properties.Title()?.to_string(),
        artist: properties.Artist()?.to_string(),
        playing: playback.PlaybackStatus()? == Status::Playing,
        app: session.SourceAppUserModelId()?.to_string(),
        shuffle,
        repeat,
        timeline: read_timeline(session, has(controls.IsPlaybackPositionEnabled())).ok().filter(|t| t.end > 0),
    })
}

fn send(session: &Session, command: &MediaCommand) -> windows::core::Result<bool> {
    match command {
        MediaCommand::TogglePlayPause => session.TryTogglePlayPauseAsync()?.join(),
        MediaCommand::Next => session.TrySkipNextAsync()?.join(),
        MediaCommand::Previous => session.TrySkipPreviousAsync()?.join(),
        MediaCommand::Shuffle(on) => session.TryChangeShuffleActiveAsync(*on)?.join(),
        MediaCommand::Repeat(mode) => {
            let mode = match mode {
                Repeat::Off => RepeatMode::None,
                Repeat::Track => RepeatMode::Track,
                Repeat::All => RepeatMode::List,
            };
            session.TryChangeAutoRepeatModeAsync(mode)?.join()
        }
        MediaCommand::Seek(position) => session.TryChangePlaybackPositionAsync(*position)?.join(),
        MediaCommand::Resume(_) => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_position_moves_on_while_playing() {
        let timeline = Timeline { end: 100, can_seek: true, position: 40, at: 1000 };
        assert_eq!(timeline.position_at(1030, true), 70);
        assert_eq!(timeline.position_at(1030, false), 40);
        assert_eq!(timeline.position_at(5000, true), 100, "never past the end");
        assert_eq!(timeline.position_at(900, true), 40, "clocks may disagree");
    }

    #[test]
    fn recognises_every_spotify() {
        assert!(is_spotify(r"C:\Users\x\AppData\Roaming\Spotify\Spotify.exe"));
        assert!(is_spotify("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(!is_spotify("chrome.exe"));
    }
}
