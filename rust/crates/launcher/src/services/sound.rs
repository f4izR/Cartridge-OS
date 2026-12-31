//! Interface sounds and screen saver music. The audio device is opened when something plays and closed
//! again shortly after: an open stream would keep the PC from ever going to sleep.

use super::asset;
use rodio::buffer::SamplesBuffer;
use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};
use std::fs::File;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

const CLIPS: [&str; 4] = ["Sounds/nav.wav", "Sounds/confirm.wav", "Sounds/tab.wav", "Splash/whoosh.mp3"];
const CLOSE_AFTER: Duration = Duration::from_secs(4);
const FADE_TICK: Duration = Duration::from_millis(50);
const FADE_STEP: f32 = 0.04;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clip {
    Navigate,
    Confirm,
    TabSwitch,
    Whoosh,
}

enum Command {
    Play(Clip),
    StartMusic(Vec<PathBuf>, f32),
    StopMusic,
}

#[derive(Clone)]
pub struct SoundPlayer(Sender<Command>);

impl SoundPlayer {
    pub fn start() -> Self {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("sound".into()).spawn(move || run(rx));
        Self(tx)
    }

    pub fn play(&self, clip: Clip) {
        let _ = self.0.send(Command::Play(clip));
    }

    /// Plays `tracks` in order, over and over, fading in to `volume`.
    pub fn start_music(&self, tracks: Vec<PathBuf>, volume: f32) {
        let _ = self.0.send(Command::StartMusic(tracks, volume));
    }

    /// Fades the music out.
    pub fn stop_music(&self) {
        let _ = self.0.send(Command::StopMusic);
    }
}

struct Music {
    sink: Sink,
    tracks: Vec<PathBuf>,
    next: usize,
    volume: f32,
    target: f32,
    stopping: bool,
}

fn run(commands: Receiver<Command>) {
    let mut clips: [Option<SamplesBuffer>; CLIPS.len()] = Default::default();
    let mut stream: Option<OutputStream> = None;
    let mut clip_sink: Option<Sink> = None;
    let mut music: Option<Music> = None;
    let mut last_used = Instant::now();
    loop {
        let wait = match (&music, &stream) {
            (Some(_), _) => FADE_TICK,
            (None, Some(_)) => Duration::from_secs(1),
            (None, None) => Duration::from_secs(3600),
        };
        match commands.recv_timeout(wait) {
            Ok(Command::Play(clip)) => {
                last_used = Instant::now();
                let Some(stream) = open(&mut stream) else { continue };
                let slot = &mut clips[clip as usize];
                if slot.is_none() {
                    *slot = decode_clip(CLIPS[clip as usize]);
                }
                if let Some(samples) = slot.clone() {
                    let sink = Sink::connect_new(stream.mixer());
                    sink.append(samples);
                    clip_sink = Some(sink); // dropping the previous sink cuts it off, so fast steps don't pile up
                }
            }
            Ok(Command::StartMusic(tracks, volume)) if !tracks.is_empty() => {
                if let Some(stream) = open(&mut stream) {
                    let sink = Sink::connect_new(stream.mixer());
                    sink.set_volume(0.0);
                    let target = volume.clamp(0.0, 1.0);
                    music = Some(Music { sink, tracks, next: 0, volume: 0.0, target, stopping: false });
                }
            }
            Ok(Command::StartMusic(..)) => {}
            Ok(Command::StopMusic) => {
                if let Some(music) = &mut music {
                    music.stopping = true;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if music.as_mut().is_some_and(|m| !m.tick()) {
            music = None;
        }
        if music.is_some() || clip_sink.as_ref().is_some_and(|s| !s.empty()) {
            last_used = Instant::now();
        } else if last_used.elapsed() > CLOSE_AFTER {
            clip_sink = None;
            stream = None;
        }
    }
}

impl Music {
    /// Moves the fade along and queues the next track. False when the music is over.
    fn tick(&mut self) -> bool {
        self.volume = if self.stopping { self.volume - FADE_STEP } else { (self.volume + FADE_STEP).min(self.target) };
        if self.stopping && self.volume <= 0.0 {
            return false;
        }
        self.sink.set_volume(self.volume);
        if self.sink.empty() {
            // Skip files that won't play, but give up if none of them do.
            let track = (0..self.tracks.len()).find_map(|_| {
                let path = &self.tracks[self.next];
                self.next = (self.next + 1) % self.tracks.len();
                Decoder::try_from(File::open(path).ok()?).ok()
            });
            match track {
                Some(track) => self.sink.append(track),
                None => return false,
            }
        }
        true
    }
}

fn open(stream: &mut Option<OutputStream>) -> Option<&OutputStream> {
    if stream.is_none() {
        let mut opened = OutputStreamBuilder::open_default_stream().ok()?;
        opened.log_on_drop(false);
        *stream = Some(opened);
    }
    stream.as_ref()
}

fn decode_clip(name: &str) -> Option<SamplesBuffer> {
    let decoder = Decoder::try_from(File::open(asset(name)).ok()?).ok()?;
    let (channels, rate) = (decoder.channels(), decoder.sample_rate());
    Some(SamplesBuffer::new(channels, rate, decoder.collect::<Vec<f32>>()))
}

/// Every bundled clip exists and decodes to something audible. Needs no audio device.
pub fn clips_are_valid() -> bool {
    CLIPS.iter().all(|name| {
        decode_clip(name).is_some_and(|clip| clip.into_iter().any(|sample| sample.abs() > 0.001))
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn bundled_clips_decode() {
        assert!(super::clips_are_valid());
    }
}
