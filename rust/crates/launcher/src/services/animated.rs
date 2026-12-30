//! Plays animated GIF and WebP backgrounds. Frames are decoded a few ahead on a thread that sleeps
//! whenever nobody is taking them, and stops when the player is dropped.

use super::artwork_cache::{to_color_image, FULLSCREEN_WIDTH};
use egui::ColorImage;
use image::codecs::{gif::GifDecoder, webp::WebPDecoder};
use image::{AnimationDecoder, Frames, ImageFormat, ImageReader};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::time::{Duration, Instant};

const FRAMES_AHEAD: usize = 5;

struct Frame {
    image: ColorImage,
    delay: Duration,
}

pub struct Player {
    frames: Receiver<Frame>,
    /// When the frame on screen has had its time.
    next_at: Option<Instant>,
    finished: bool,
}

pub fn may_be_animated(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif") || e.eq_ignore_ascii_case("webp"))
}

impl Player {
    pub fn open(path: PathBuf) -> Self {
        let (tx, frames) = sync_channel(FRAMES_AHEAD);
        let _ = std::thread::Builder::new().name("animation".into()).spawn(move || {
            while play_once(&path, &tx) {}
        });
        Self { frames, next_at: None, finished: false }
    }

    /// The next frame if it is due.
    pub fn poll(&mut self, now: Instant) -> Option<ColorImage> {
        if self.next_at.is_some_and(|at| now < at) {
            return None;
        }
        match self.frames.try_recv() {
            Ok(frame) => {
                // Keep the rhythm, unless we have fallen far behind (hidden window, slow decode).
                let base = self.next_at.filter(|&at| now - at < Duration::from_millis(250)).unwrap_or(now);
                self.next_at = Some(base + frame.delay);
                Some(frame.image)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.finished = true;
                None
            }
        }
    }

    /// How long until `poll` is worth calling again. `None` once the animation is over.
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        (!self.finished)
            .then(|| self.next_at.map_or(Duration::ZERO, |at| at.saturating_duration_since(now)).max(Duration::from_millis(5)))
    }
}

/// Decodes the file from start to end. False when it should not be played again: it has a single frame,
/// it is broken, or the player is gone.
fn play_once(path: &Path, tx: &SyncSender<Frame>) -> bool {
    let Some(frames) = open_frames(path) else { return false };
    let mut count = 0;
    for frame in frames {
        let Ok(frame) = frame else { break };
        let delay = frame_delay(Duration::from(frame.delay()));
        let mut buffer = frame.into_buffer();
        if buffer.width() > FULLSCREEN_WIDTH {
            let height = (buffer.height() as u64 * FULLSCREEN_WIDTH as u64 / buffer.width() as u64).max(1) as u32;
            buffer = image::imageops::thumbnail(&buffer, FULLSCREEN_WIDTH, height);
        }
        if tx.send(Frame { image: to_color_image(buffer), delay }).is_err() {
            return false;
        }
        count += 1;
    }
    count > 1
}

fn open_frames(path: &Path) -> Option<Frames<'static>> {
    let format = ImageReader::open(path).ok()?.with_guessed_format().ok()?.format()?;
    let file = BufReader::new(File::open(path).ok()?);
    match format {
        ImageFormat::Gif => Some(GifDecoder::new(file).ok()?.into_frames()),
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(file).ok()?;
            decoder.has_animation().then(|| decoder.into_frames())
        }
        _ => None,
    }
}

/// Browsers treat delays of 10 ms and less as "unspecified" and use 100 ms.
fn frame_delay(delay: Duration) -> Duration {
    if delay <= Duration::from_millis(10) { Duration::from_millis(100) } else { delay }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Frame as ImageFrame, Rgba, RgbaImage};

    #[test]
    fn loops_a_gif_and_stops_on_a_still() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, colours: &[u8]| {
            let path = dir.path().join(name);
            let mut encoder = GifEncoder::new(File::create(&path).unwrap());
            for &c in colours {
                let image = RgbaImage::from_pixel(8, 8, Rgba([c, 0, 0, 255]));
                encoder.encode_frame(ImageFrame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(50, 1))).unwrap();
            }
            path
        };

        let mut player = Player::open(write("two.gif", &[0, 255]));
        let mut now = Instant::now();
        let mut reds = Vec::new();
        while reds.len() < 5 {
            if let Some(image) = player.poll(now) {
                reds.push(image.pixels[0].r() > 128);
                assert!(player.poll(now).is_none(), "the next frame isn't due yet");
                assert_eq!(player.wait(now), Some(Duration::from_millis(50)));
                now += Duration::from_millis(50);
            }
            std::thread::yield_now();
        }
        assert_eq!(reds, [false, true, false, true, false]);

        let mut still = Player::open(write("one.gif", &[9]));
        let deadline = Instant::now() + Duration::from_secs(5);
        while still.wait(Instant::now()).is_some() && Instant::now() < deadline {
            still.next_at = None;
            still.poll(Instant::now());
            std::thread::yield_now();
        }
        assert!(still.wait(Instant::now()).is_none());
    }

    #[test]
    fn tiny_delays_are_slowed_down() {
        assert_eq!(frame_delay(Duration::ZERO), Duration::from_millis(100));
        assert_eq!(frame_delay(Duration::from_millis(20)), Duration::from_millis(20));
    }
}
