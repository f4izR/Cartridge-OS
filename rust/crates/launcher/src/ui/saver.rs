//! The screen saver: slowly changing photos behind a large clock.

use super::fonts;
use super::widgets::{gradient_polygon, picture};
use crate::app::UiHandle;
use crate::services::artwork_cache::{self, FULLSCREEN_WIDTH};
use crate::services::asset;
use crate::services::pool::Pool;
use egui::{vec2, Align2, Color32, Context, FontId, Painter, Pos2, Rect, TextureHandle, TextureOptions, Vec2};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const EACH_IMAGE: Duration = Duration::from_secs(12);
const CROSSFADE: f32 = 3.0;
const FADE_OUT: f32 = 0.25;

pub struct Saver {
    images: Vec<PathBuf>,
    next: usize,
    current: Option<TextureHandle>,
    previous: Option<TextureHandle>,
    changed: Instant,
    loading: bool,
    leaving: Option<Instant>,
}

/// The files in the user's folder, or the built-in ones, in random order.
pub fn playlist(folder: Option<&str>, built_in: &str, extensions: &[&str]) -> Vec<PathBuf> {
    let list = |dir: &Path| -> Vec<PathBuf> {
        let entries = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
        entries
            .filter(|p| p.extension().is_some_and(|e| extensions.iter().any(|x| e.eq_ignore_ascii_case(x))))
            .collect()
    };
    let mut files = folder.map(|f| list(Path::new(f))).unwrap_or_default();
    if files.is_empty() {
        files = list(&asset(built_in));
    }
    shuffle(&mut files);
    files
}

fn shuffle<T>(items: &mut [T]) {
    for i in (1..items.len()).rev() {
        items.swap(i, getrandom::u32().unwrap_or(0) as usize % (i + 1));
    }
}

impl Saver {
    pub fn new(folder: Option<&str>) -> Self {
        Self {
            images: playlist(folder, "ScreenSaver/Images", &["jpg", "jpeg", "png", "bmp"]),
            next: 0,
            current: None,
            previous: None,
            changed: Instant::now(),
            loading: false,
            leaving: None,
        }
    }

    pub fn leave(&mut self) {
        self.leaving.get_or_insert_with(Instant::now);
    }

    /// True once it has faded out.
    pub fn show(&mut self, ctx: &Context, decoding: &Pool, ui: &UiHandle) -> bool {
        let due = self.current.is_none() || self.changed.elapsed() >= EACH_IMAGE;
        let only_one = self.images.len() == 1 && self.current.is_some();
        if due && !self.loading && !self.images.is_empty() && !only_one {
            self.loading = true;
            let path = self.images[self.next % self.images.len()].clone();
            self.next += 1;
            let ui = ui.clone();
            decoding.run(move || {
                let image = artwork_cache::load(&path, FULLSCREEN_WIDTH);
                ui.post(move |app| {
                    let Some((ctx, saver)) = app.saver_ui() else { return };
                    saver.loading = false;
                    match image {
                        Some(image) => {
                            let texture = ctx.load_texture("saver", image, TextureOptions::LINEAR);
                            saver.previous = saver.current.replace(texture);
                            saver.changed = Instant::now();
                        }
                        // Unreadable: drop it, so a folder full of broken files can't spin forever.
                        None => saver.images.retain(|p| *p != path),
                    }
                });
            });
        }

        ctx.set_cursor_icon(egui::CursorIcon::None);
        let screen = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::background());
        painter.rect_filled(screen, 0.0, Color32::BLACK);
        let t = (self.changed.elapsed().as_secs_f32() / CROSSFADE).min(1.0);
        let eased = 0.5 - 0.5 * (t * std::f32::consts::PI).cos();
        if t >= 1.0 {
            self.previous = None;
        }
        for (texture, alpha) in [(&self.previous, 1.0), (&self.current, eased)] {
            if let Some(texture) = texture {
                picture(&painter, texture.id(), texture.size_vec2(), screen, 0.0, true, 1.0, Color32::WHITE.gamma_multiply(alpha));
            }
        }
        vignette(&painter, screen);

        let now = chrono::Local::now();
        let centre = screen.center();
        shadowed(&painter, centre - vec2(0.0, 18.0), &now.format("%-I:%M %p").to_string(), fonts::light(130.0), 1.0);
        shadowed(&painter, centre + vec2(0.0, 84.0), &now.format("%-d %B, %Y").to_string(), fonts::semibold(28.0), 0.85);

        let gone = self.leaving.map_or(0.0, |at| at.elapsed().as_secs_f32() / FADE_OUT).min(1.0);
        painter.rect_filled(screen, 0.0, Color32::BLACK.gamma_multiply(gone));
        if t < 1.0 || self.leaving.is_some() {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        gone >= 1.0
    }
}

fn shadowed(painter: &Painter, at: Pos2, text: &str, font: FontId, alpha: f32) {
    let offsets = [(3.0, 0.0), (-3.0, 0.0), (0.0, 3.0), (0.0, -3.0), (2.0, 2.0), (-2.0, 2.0), (2.0, -2.0), (-2.0, -2.0), (0.0, 6.0)];
    for (x, y) in offsets {
        painter.text(at + vec2(x, y), Align2::CENTER_CENTER, text, font.clone(), Color32::from_black_alpha(26));
    }
    painter.text(at, Align2::CENTER_CENTER, text, font, Color32::WHITE.gamma_multiply(alpha));
}

/// Darkens the corners: a ring of quads from the ellipse's edge outwards.
fn vignette(painter: &Painter, screen: Rect) {
    const STEPS: usize = 48;
    let radius = screen.size() * 0.9;
    let at = |i: usize, r: f32| -> Pos2 {
        let angle = std::f32::consts::TAU * i as f32 / STEPS as f32;
        screen.center() + Vec2::angled(angle) * radius * r
    };
    let dark = Color32::from_black_alpha(0x66);
    for i in 0..STEPS {
        let inner = [at(i, 0.55), at(i + 1, 0.55)];
        painter.add(gradient_polygon(&[inner[0], at(i, 1.0), at(i + 1, 1.0), inner[1]], |p| {
            if inner.contains(&p) { Color32::TRANSPARENT } else { dark }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_photos_and_music_are_found() {
        assert!(playlist(None, "ScreenSaver/Images", &["jpg"]).len() >= 5);
        assert!(playlist(Some(r"C:\no\such\folder"), "ScreenSaver/Sound", &["mp3"]).len() >= 5);
        let mut items: Vec<u32> = (0..50).collect();
        shuffle(&mut items);
        items.sort();
        assert_eq!(items, (0..50).collect::<Vec<_>>());
    }
}
