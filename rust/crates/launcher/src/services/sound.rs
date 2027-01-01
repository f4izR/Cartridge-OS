//! Interface sounds. The audio device is opened when something plays and closed
//! again shortly after: an open stream would keep the PC from ever going to sleep.

use super::asset;
use rodio::buffer::SamplesBuffer;
use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};
use std::fs::File;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

const CLIPS: [&str; 5] = ["Sounds/nav.wav", "Sounds/confirm.wav", "Sounds/tab.wav", "Splash/whoosh.mp3", "Splash/insert.wav"];
const CLOSE_AFTER: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clip {
    Navigate,
    Confirm,
    TabSwitch,
    Whoosh,
    /// A cartridge clicking into its console.
    Insert,
}

#[derive(Clone)]
pub struct SoundPlayer(Sender<Clip>);

impl SoundPlayer {
    pub fn start() -> Self {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("sound".into()).spawn(move || run(rx));
        Self(tx)
    }

    pub fn play(&self, clip: Clip) {
        let _ = self.0.send(clip);
    }
}

fn run(commands: Receiver<Clip>) {
    let mut clips: [Option<SamplesBuffer>; CLIPS.len()] = Default::default();
    let mut stream: Option<OutputStream> = None;
    let mut clip_sink: Option<Sink> = None;
    let mut last_used = Instant::now();
    loop {
        let wait = Duration::from_secs(if stream.is_some() { 1 } else { 3600 });
        match commands.recv_timeout(wait) {
            Ok(clip) => {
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
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if clip_sink.as_ref().is_some_and(|s| !s.empty()) {
            last_used = Instant::now();
        } else if last_used.elapsed() > CLOSE_AFTER {
            clip_sink = None;
            stream = None;
        }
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
    let mut samples: Vec<f32> = decoder.collect();
    if name.starts_with("Sounds/") {
        // Some of these start with a fifth of a second of silence. They have to answer a press at once, and
        // the next press would cut them off before they were heard.
        let quiet = samples.iter().position(|s| s.abs() > 0.004).unwrap_or(0);
        samples.drain(..quiet - quiet % channels as usize);
    }
    Some(SamplesBuffer::new(channels, rate, samples))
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

    #[test]
    fn interface_sounds_start_at_once() {
        for name in super::CLIPS.into_iter().filter(|n| n.starts_with("Sounds/")) {
            let clip = super::decode_clip(name).unwrap();
            assert!(clip.take(200).any(|sample| sample.abs() > 0.004), "{name}");
        }
    }
}
