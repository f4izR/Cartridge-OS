//! The full-screen picture shown while a game starts.

use super::widgets::{ease_out_cubic, elided, picture};
use super::{fonts, splash};
use crate::app::UiHandle;
use crate::services::artwork_cache::{self, FULLSCREEN_WIDTH};
use crate::services::pool::Pool;
use crate::services::theme;
use egui::{pos2, vec2, Align2, Color32, ColorImage, Context, Rect, TextureHandle, TextureOptions};
use std::time::Instant;

const FADE_OUT: f32 = 0.32;

/// What to show behind the title.
#[derive(Clone)]
pub enum Backdrop {
    /// Shown whole, over a blurred copy of itself.
    Wide(String),
    /// Box art, filling the screen.
    Tall(String),
    None,
}

pub struct Launching {
    title: String,
    wide: bool,
    started: Option<Instant>,
    sharp: Option<TextureHandle>,
    blurred: Option<TextureHandle>,
    loaded: Option<Instant>,
    leaving: Option<Instant>,
}

impl Launching {
    pub fn new(title: String, backdrop: Backdrop, decoding: &Pool, ui: UiHandle) -> Self {
        let wide = matches!(backdrop, Backdrop::Wide(_));
        if let Backdrop::Wide(path) | Backdrop::Tall(path) = backdrop {
            decoding.run(move || {
                let sharp = artwork_cache::load(path.as_ref(), FULLSCREEN_WIDTH);
                let blurred = if wide { artwork_cache::load_blurred(path.as_ref()) } else { None };
                ui.post(move |app| {
                    if let Some((ctx, launching)) = app.launching_ui() {
                        launching.set_pictures(&ctx, sharp, blurred);
                    }
                });
            });
        }
        Self { title, wide, started: None, sharp: None, blurred: None, loaded: None, leaving: None }
    }

    fn set_pictures(&mut self, ctx: &Context, sharp: Option<ColorImage>, blurred: Option<ColorImage>) {
        let texture = |image| ctx.load_texture("launching", image, TextureOptions::LINEAR);
        self.sharp = sharp.map(texture);
        self.blurred = blurred.map(texture);
        self.loaded = Some(Instant::now());
    }

    pub fn leave(&mut self) {
        self.leaving.get_or_insert_with(Instant::now);
    }

    /// True once it has faded out.
    pub fn show(&mut self, ctx: &Context) -> bool {
        let now = self.started.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
        ctx.request_repaint();
        ctx.set_cursor_icon(egui::CursorIcon::None);
        let screen = ctx.content_rect();
        let mut painter = ctx.layer_painter(egui::LayerId::background());
        painter.rect_filled(screen, 0.0, Color32::BLACK);
        painter.multiply_opacity((now / 0.35).min(1.0));

        if let Some(age) = self.loaded.map(|at| at.elapsed().as_secs_f32()) {
            let tint = Color32::WHITE.gamma_multiply((age / 0.45).min(1.0));
            if let Some(blurred) = &self.blurred {
                picture(&painter, blurred.id(), blurred.size_vec2(), screen, 0.0, true, 1.0, tint);
            }
            if let Some(sharp) = &self.sharp {
                let slow = (now / 6.0).min(1.0);
                let zoom = if self.wide { 1.05 - 0.05 * ease_out_cubic(age / 0.8) } else { 1.0 + 0.08 * (1.0 - (1.0 - slow).powi(2)) };
                picture(&painter, sharp.id(), sharp.size_vec2(), screen, 0.0, !self.wide, zoom, tint);
            }
        }
        let shade = Rect::from_min_max(pos2(screen.left(), screen.bottom() - 380.0), screen.max);
        splash::scrim(&painter, shade, 0.9);

        let rise = ease_out_cubic((now - 0.25) / 0.65);
        painter.multiply_opacity(rise);
        let title = elided(&painter, &self.title, fonts::bold(38.0), Color32::WHITE, 900.0_f32.min(screen.width() - 80.0), 2);
        let bottom = screen.bottom() - 96.0 + 40.0 * (1.0 - rise);
        let pulse = 0.725 + 0.275 * (now * std::f32::consts::PI / 0.9).cos();
        painter.text(pos2(screen.center().x, bottom), Align2::CENTER_BOTTOM, "Launching...", fonts::regular(17.0), theme::TEXT_SECONDARY.gamma_multiply(pulse));
        painter.galley(pos2(screen.center().x, bottom - 33.0) - vec2(title.size().x / 2.0, title.size().y), title, Color32::WHITE);

        let gone = self.leaving.map_or(0.0, |at| at.elapsed().as_secs_f32() / FADE_OUT).min(1.0);
        ctx.layer_painter(egui::LayerId::background()).rect_filled(screen, 0.0, Color32::BLACK.gamma_multiply(gone));
        gone >= 1.0
    }
}
