//! What is playing in Spotify, a browser and so on, through Windows' media transport controls. Spotify
//! comes first whenever it is open, unless it is paused while something else plays.

use super::artwork_cache;
use crate::platform::{icon, windowing};
use egui::ColorImage;
use std::collections::HashMap;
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
/// After a button was pressed, look more often for this long, and then say how things really are.
const SETTLE: Duration = Duration::from_millis(1600);
/// Until then, what it reports may still be from before the press.
pub const CATCH_UP: Duration = Duration::from_millis(1400);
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
    /// What the user calls that app.
    pub name: String,
    pub service: Service,
    /// `None` where the app has no such button.
    pub shuffle: Option<bool>,
    pub repeat: Option<Repeat>,
    pub timeline: Option<Timeline>,
}

/// The music services with something extra to offer here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Service {
    Spotify,
    YouTubeMusic,
    #[default]
    Other,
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

    /// For showing a pause or resume before the player has confirmed it.
    pub fn rebase(&mut self, was_playing: bool) {
        (self.position, self.at) = (self.position(was_playing), now_ticks());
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

/// By the app's own ID or path, and the name people know it by.
pub fn service_of(app: &str, name: &str) -> Service {
    let (app, name) = (app.to_ascii_lowercase(), name.to_ascii_lowercase());
    // The second one is what Chrome and Edge call the site when it is installed as an app, the last one when it
    // has a window of its own, which they shorten.
    const YOUTUBE_MUSIC: [&str; 6] = ["youtube music", "cinhimbnkkaeohfgghhklpknlkffjgod", "youtube-music", "youtubemusic", "ytmdesktop", "music.yout"];
    if app.contains("spotify") || name == "spotify" {
        Service::Spotify
    } else if YOUTUBE_MUSIC.iter().any(|known| app.contains(known) || name.contains(known)) {
        Service::YouTubeMusic
    } else {
        Service::Other
    }
}

/// Browsers report themselves, not the page. Their window titles tell which one it is, while that page is in
/// front. Otherwise it is taken to be the same as before.
fn service_in_browser(titles: &[String], track: &str, before: Service) -> Service {
    let is_music = |title: &&String| title.contains("YouTube Music");
    // The window named after the track, if there is one.
    let own = titles.iter().filter(|t| !track.is_empty() && t.contains(track));
    match own.clone().next() {
        Some(_) if own.clone().any(|t| is_music(&t)) => Service::YouTubeMusic,
        Some(_) => Service::Other,
        None if titles.iter().any(|t| is_music(&t)) => Service::YouTubeMusic,
        None => before,
    }
}

fn is_browser(app: &str) -> bool {
    const BROWSERS: [&str; 8] = ["chrome", "chromium", "msedge", "brave", "vivaldi", "opera", "firefox", "zen.exe"];
    // Firefox and its relatives go by sixteen hex digits that depend on where they are installed.
    let family = app.len() == 16 && app.bytes().all(|b| b.is_ascii_hexdigit());
    let app = app.to_ascii_lowercase();
    family || app == "zen" || BROWSERS.iter().any(|known| app.contains(known))
}

/// The name for an app's ID or path.
fn app_name(app: &str) -> String {
    let known = match service_of(app, "") {
        Service::Spotify => Some("Spotify".to_owned()),
        Service::YouTubeMusic => Some(super::youtube::NAME.to_owned()),
        Service::Other => icon::app_name(app),
    };
    known.unwrap_or_else(|| {
        let file = app.rsplit(['\\', '/']).next().unwrap_or(app);
        file.strip_suffix(".exe").unwrap_or(file).to_owned()
    })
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
    Pause,
    Next,
    Previous,
    Shuffle(bool),
    Repeat(Repeat),
    /// To this many ticks into the track.
    Seek(i64),
    /// Start playback as soon as this just-launched exe or service offers a session.
    Resume(String, Service),
    /// Shows this service's player while it is open, even if something else is playing. `None` for whatever plays.
    Prefer(Option<Service>),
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
            let mut resume: Option<(String, Service, Instant)> = None;
            let mut cover: Option<u64> = None;
            let mut cover_tries = 0;
            let mut settling: Option<Instant> = None;
            let mut names = Names::default();
            let mut prefer = None;
            loop {
                let command = match rx.recv_timeout(if settling.is_some() { POLL / 8 } else if resume.is_some() { POLL / 2 } else { POLL }) {
                    Ok(command) => Some(command),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                let all = Sessions::now(&manager, &mut names);
                let session = match command {
                    Some(MediaCommand::Resume(exe, service)) => {
                        resume = Some((exe, service, Instant::now() + RESUME_TIMEOUT));
                        all.pick(prefer)
                    }
                    Some(MediaCommand::Prefer(service)) => {
                        prefer = service;
                        all.pick(prefer)
                    }
                    Some(command) => {
                        let session = all.pick(prefer);
                        if let Some(session) = &session {
                            if command == MediaCommand::TogglePlayPause && !is_playing(session) {
                                all.hush_others(session);
                            }
                            let _ = send(session, &command);
                            settling = Some(Instant::now() + SETTLE);
                        }
                        session
                    }
                    None => all.pick(prefer),
                };
                let mut state = session.as_ref().and_then(|s| read(s).ok());
                if let Some(state) = &mut state {
                    (state.name, state.service) = names.look_up(&state.app, &state.title);
                }
                if let Some((exe, service, deadline)) = &resume {
                    let started = all.0.iter().find(|(_, app, s)| app.eq_ignore_ascii_case(exe) || (*service != Service::Other && s == service));
                    if let Some((session, ..)) = started {
                        all.hush_others(session);
                        let _ = session.TryPlayAsync().and_then(|r| r.join());
                    }
                    if started.is_some() || Instant::now() > *deadline {
                        resume = None;
                    }
                }
                let settled = settling.take_if(|until| Instant::now() >= *until).is_some();
                if state != current || settled {
                    let app = |s: &Option<NowPlaying>| s.as_ref().map(|s| s.app.clone());
                    let new_icon = (app(&state) != app(&current)).then(|| icon::for_app(&app(&state)?)).flatten();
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

/// Names and services by app ID, which take a while to find out.
#[derive(Default)]
struct Names(HashMap<String, (String, Service)>);

impl Names {
    fn look_up(&mut self, app: &str, track: &str) -> (String, Service) {
        let (name, service) = self.0.entry(app.to_owned()).or_insert_with(|| {
            let name = app_name(app);
            let service = service_of(app, &name);
            (name, service)
        });
        if is_browser(app) && service_of(app, name) == Service::Other {
            *service = service_in_browser(&windowing::browser_titles(), track, *service);
        }
        (if *service == Service::YouTubeMusic { super::youtube::NAME.to_owned() } else { name.clone() }, *service)
    }
}

fn is_playing(session: &Session) -> bool {
    session.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).is_ok_and(|status| status == Status::Playing)
}

/// Every player that is open: with its app ID and service, the one Windows considers current first.
struct Sessions(Vec<(Session, String, Service)>);

impl Sessions {
    fn now(manager: &Manager, names: &mut Names) -> Self {
        let id = |s: &Session| s.SourceAppUserModelId().map(|app| app.to_string()).unwrap_or_default();
        let all: Vec<Session> = manager.GetSessions().map(|sessions| sessions.into_iter().collect()).unwrap_or_default();
        let current = manager.GetCurrentSession().ok();
        // For trying out other players while Spotify is open.
        let hidden = cfg!(debug_assertions) && std::env::var_os("CARTRIDGEOS_TEST_IGNORE_SPOTIFY").is_some();
        let list = current.iter().cloned().chain(all.into_iter().filter(|s| current.as_ref() != Some(s)));
        let list = list.map(|session| {
            let app = id(&session);
            let service = names.look_up(&app, "").1;
            (session, app, service)
        });
        Self(list.filter(|(.., service)| !hidden || *service != Service::Spotify).collect())
    }

    /// The wanted service's if that is open. Otherwise something playing beats something paused, and Spotify
    /// beats the rest.
    fn pick(&self, prefer: Option<Service>) -> Option<Session> {
        let of = |service| self.0.iter().filter(move |(.., s)| *s == service).map(|(session, ..)| session);
        if let Some(wanted) = prefer.and_then(|service| of(service).find(|s| is_playing(s)).or_else(|| of(service).next())) {
            return Some(wanted.clone());
        }
        let all = || of(Service::Spotify).chain(self.0.iter().filter(|(.., s)| *s != Service::Spotify).map(|(session, ..)| session));
        all().find(|s| is_playing(s)).or_else(|| all().next()).cloned()
    }

    /// Two music services at once help nobody.
    fn hush_others(&self, but: &Session) {
        for (session, _, service) in &self.0 {
            if session != but && *service != Service::Other && is_playing(session) {
                let _ = session.TryPauseAsync().and_then(|r| r.join());
            }
        }
    }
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
        name: String::new(),
        service: Service::Other,
        shuffle,
        repeat,
        timeline: read_timeline(session, has(controls.IsPlaybackPositionEnabled())).ok().filter(|t| t.end > 0),
    })
}

fn send(session: &Session, command: &MediaCommand) -> windows::core::Result<bool> {
    match command {
        MediaCommand::TogglePlayPause => session.TryTogglePlayPauseAsync()?.join(),
        MediaCommand::Pause => session.TryPauseAsync()?.join(),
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
        MediaCommand::Resume(..) | MediaCommand::Prefer(_) => Ok(false),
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
    fn recognises_the_services() {
        assert_eq!(service_of(r"C:\Users\x\AppData\Roaming\Spotify\Spotify.exe", ""), Service::Spotify);
        assert_eq!(service_of("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", ""), Service::Spotify);
        assert_eq!(service_of("Chrome._crx_cinhimbnkkaeohfgghhklpknlkffjgod", ""), Service::YouTubeMusic);
        assert_eq!(service_of("com.github.th-ch.youtube-music", ""), Service::YouTubeMusic);
        assert_eq!(service_of("MSEdge.music.youtcom_/watch.Default", ""), Service::YouTubeMusic);
        assert_eq!(service_of("Chrome._crx_x", "YouTube Music"), Service::YouTubeMusic);
        assert_eq!(service_of("chrome.exe", "Google Chrome"), Service::Other);
    }

    #[test]
    fn tells_youtube_music_from_other_pages() {
        use Service::*;
        let titles = |t: &str| vec![t.to_owned(), "Inbox - Google Chrome".to_owned()];
        assert_eq!(service_in_browser(&titles("Song | YouTube Music - Google Chrome"), "Song", Other), YouTubeMusic);
        assert_eq!(service_in_browser(&titles("News"), "Song", YouTubeMusic), YouTubeMusic, "its tab may be in the background");
        assert_eq!(service_in_browser(&titles("A video - YouTube - Google Chrome"), "A video", YouTubeMusic), Other);
        assert_eq!(service_in_browser(&titles("News"), "Song", Other), Other);
        assert_eq!(service_in_browser(&titles("Home | YouTube Music - Google Chrome"), "Inbox", YouTubeMusic), Other, "another tab made a sound");
        assert!(is_browser("MSEdge") && is_browser("308046B0AF4A39CB") && is_browser("F0DC299D809B9700") && !is_browser("vlc.exe"));
    }
}
