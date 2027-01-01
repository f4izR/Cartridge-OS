//! The selected game's artwork behind the Home screen.

use super::widgets::{cover_uv, vertical_gradient};
use crate::model::Model;
use crate::services::artwork_cache;
use egui::epaint::RectShape;
use egui::{vec2, Color32, CornerRadius, Rect, TextureHandle, TextureOptions, Ui};
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

/// Holding a direction shouldn't decode every picture it passes.
const DEBOUNCE: Duration = Duration::from_millis(120);
const FADE: f32 = 0.25;
const SCRIM: Color32 = Color32::from_rgb(0x0E, 0x14, 0x20);
pub const ZOOM: f32 = 1.08;
const PAN_SECONDS: f32 = 48.0;

#[derive(Clone, PartialEq)]
struct Source {
    game: i64,
    path: Option<String>,
    /// No wide picture, so the portrait cover is blurred into a colour backdrop.
    soft: bool,
}

#[derive(Default)]
pub struct Background {
    wanted: Option<Source>,
    wanted_since: Option<Instant>,
    requested: bool,
    picture: Option<TextureHandle>,
    shown_at: Option<Instant>,
    /// Seconds of panning shown.
    drift: f32,
}

impl Background {
    /// `still` where hardly anything of it shows, so moving it would be wasted work.
    pub fn show(&mut self, ui: &Ui, rect: Rect, still: bool, model: &mut Model) {
        let now = Instant::now();
        self.follow_selection(ui, rect, model, now);
        // On battery power it rests, too.
        let still = still || model.device_battery.is_some_and(|b| !b.plugged_in);
        if self.picture.is_some() && !still && ui.input(|i| i.focused) {
            // stable_dt predicts 1/60 when the repaint was requested for later, which would halve the pan.
            self.drift += ui.input(|i| i.unstable_dt).min(0.1);
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        }

        let alpha = self.shown_at.map_or(1.0, |at| (at.elapsed().as_secs_f32() / FADE).min(1.0));
        if alpha < 1.0 {
            ui.ctx().request_repaint();
        }
        let tint = Color32::WHITE.gamma_multiply(alpha);
        let painter = ui.painter();
        if let Some(texture) = &self.picture {
            let uv = pan(cover_uv(texture.size_vec2(), rect.size(), ZOOM), self.drift);
            painter.add(RectShape::filled(rect, CornerRadius::from(0.0), tint).with_texture(texture.id(), uv));
        }
        // Darkens the bottom for the text and carousel, and the top for the header.
        let at = |t: f32| rect.top() + rect.height() * t;
        let band = |from, to| Rect::from_x_y_ranges(rect.x_range(), at(from)..=at(to));
        painter.add(vertical_gradient(band(0.3, 0.72), Color32::TRANSPARENT, SCRIM.gamma_multiply(0.62)));
        painter.add(vertical_gradient(band(0.72, 1.0), SCRIM.gamma_multiply(0.62), SCRIM.gamma_multiply(0.92)));
        painter.add(vertical_gradient(band(0.0, 0.2), SCRIM.gamma_multiply(0.6), Color32::TRANSPARENT));
    }

    fn follow_selection(&mut self, ui: &Ui, rect: Rect, model: &mut Model, now: Instant) {
        let source = model.library.selected().map(|tile| {
            let wide = tile.landscape();
            Source {
                game: tile.game.id,
                path: wide.map(str::to_owned).or_else(|| tile.game.artwork_path.clone()),
                soft: wide.is_none(),
            }
        });
        if source != self.wanted {
            self.wanted = source;
            self.wanted_since = Some(now);
            self.requested = false;
        }
        if self.requested {
            return;
        }
        let waited = self.wanted_since.map_or(DEBOUNCE, |at| now - at);
        if waited < DEBOUNCE {
            ui.ctx().request_repaint_after(DEBOUNCE - waited);
            return;
        }
        self.requested = true;
        let Some(source) = self.wanted.clone() else {
            return self.clear();
        };
        model.fetch_missing_hero(source.game);
        let Some(path) = source.path.clone() else {
            return self.clear();
        };
        // Size for the whole monitor so going fullscreen from a small window doesn't upscale,
        // and the disk cache keeps one copy per monitor size.
        let monitor = crate::platform::windowing::foreground_monitor();
        let window_size = rect.size() * ui.ctx().pixels_per_point();
        let monitor_size = vec2((monitor.right - monitor.left).max(0) as f32, (monitor.bottom - monitor.top).max(0) as f32);
        let size = (vec2(window_size.x.max(monitor_size.x), window_size.y.max(monitor_size.y)) * ZOOM).ceil();
        let (width, height) = (size.x.max(1.0) as u32, size.y.max(1.0) as u32);
        let ui = model.ui.clone();
        model.decoding.run(move || {
            let image = if source.soft {
                artwork_cache::load_blurred(path.as_ref())
            } else {
                artwork_cache::load_covering(path.as_ref(), width, height)
            };
            ui.post(move |app| {
                let Some((ctx, state)) = app.launcher_ui() else { return };
                let background = &mut state.background;
                if background.wanted.as_ref() != Some(&source) {
                    return; // the selection moved on
                }
                background.picture = image.map(|image| ctx.load_texture("background", image, TextureOptions::LINEAR));
                background.shown_at = Some(Instant::now());
                background.drift = 0.0;
            });
        });
    }

    fn clear(&mut self) {
        self.picture = None;
        self.drift = 0.0;
    }
}

/// Shifts the visible part of a zoomed picture within its slack, so it never leaves the image.
pub fn pan(uv: Rect, seconds: f32) -> Rect {
    let slack = vec2((1.0 - uv.width()) / 2.0, (1.0 - uv.height()) / 2.0);
    let amplitude = vec2(slack.x.min(0.04 * uv.width()), slack.y.min(0.04 * uv.height()));
    let offset = vec2(
        amplitude.x * (TAU * seconds / PAN_SECONDS).sin(),
        amplitude.y * (TAU * seconds / (PAN_SECONDS * 1.6)).sin(),
    );
    // Clamp against the real edges so rounding can't push the uv past 0..1.
    uv.translate(vec2(
        offset.x.clamp(-uv.min.x, 1.0 - uv.max.x),
        offset.y.clamp(-uv.min.y, 1.0 - uv.max.y),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pans_within_the_picture() {
        let target = vec2(1920.0, 1080.0);
        for picture in [vec2(3840.0, 1240.0), target] {
            let uv = cover_uv(picture, target, ZOOM);
            assert_eq!(pan(uv, 0.0), uv);
            for seconds in [0.0, 1.0, 7.5, 12.0, 24.0, 36.0, 48.0, 100.0] {
                let moved = pan(uv, seconds);
                assert!(moved.min.x >= 0.0 && moved.min.y >= 0.0 && moved.max.x <= 1.0 && moved.max.y <= 1.0);
                assert_eq!(moved.size(), uv.size());
            }
        }
    }
}
