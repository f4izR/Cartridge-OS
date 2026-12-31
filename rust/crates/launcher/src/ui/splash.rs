//! The animated logo shown while the launcher starts.

use super::widgets::{ease_out_cubic, gradient_polygon, lerp_color};
use super::{fonts, logo};
use egui::{pos2, vec2, Align2, Color32, Context, Rect};
use std::time::Instant;

pub const SIZE: (f64, f64) = (560.0, 360.0);
const BACKGROUND: Color32 = Color32::from_rgb(0x0A, 0x0D, 0x14);
const LENGTH: f32 = 2.4;

#[derive(Default)]
pub struct Splash {
    started: Option<Instant>,
}

/// How far an animation starting at `from` seconds and lasting `length` has come.
fn phase(now: f32, from: f32, length: f32) -> f32 {
    ((now - from) / length).clamp(0.0, 1.0)
}

/// Overshoots a little before settling.
fn back_out(t: f32) -> f32 {
    let u = t - 1.0;
    1.0 + 2.2 * u * u * u + 1.2 * u * u
}

impl Splash {
    /// True once the animation is over.
    pub fn show(&mut self, ctx: &Context) -> bool {
        let now = self.started.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
        ctx.request_repaint();
        let screen = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::background());
        painter.rect_filled(screen, 0.0, BACKGROUND);

        let mut painter = painter;
        painter.multiply_opacity(phase(now, 0.0, 0.15));
        let grow = 0.85 + 0.19 * back_out(phase(now, 0.0, 0.9)) - 0.04 * phase(now, 0.9, 0.3);
        let (white, bold) = (fonts::black(40.0 * grow), fonts::bold(40.0 * grow));
        let name = painter.layout_no_wrap("Cartridge".into(), white, Color32::WHITE);
        let suffix = painter.layout_no_wrap("-os".into(), bold, logo::LIGHT);
        let mark = logo::SIZE * grow;
        let gap = 18.0 * grow;
        let width = mark.x + gap + name.size().x + suffix.size().x;
        let left = screen.center().x - width / 2.0;

        logo::paint(&painter, pos2(left, screen.center().y - mark.y / 2.0), grow, logo::Progress {
            shell: phase(now, 0.0, 0.85),
            lines: [phase(now, 0.65, 0.4), phase(now, 0.7, 0.4)],
            diamond: phase(now, 0.8, 0.5),
            housing: phase(now, 1.25, 0.5),
            fill: phase(now, 1.3, 0.55),
        });

        let t = ease_out_cubic(phase(now, 1.75, 0.5));
        painter.multiply_opacity(t);
        let at = pos2(left + mark.x + gap - 16.0 * (1.0 - t), screen.center().y);
        let (name_width, name_height) = (name.size().x, name.size().y);
        painter.galley(at - vec2(0.0, name_height / 2.0), name, Color32::WHITE);
        painter.text(at + vec2(name_width, 0.0), Align2::LEFT_CENTER, "-os", suffix.job.sections[0].format.font_id.clone(), lerp_color(logo::LIGHT, logo::DEEP, 0.5));
        now >= LENGTH
    }
}

/// Darkens the bottom of a full-screen picture so text on it stays readable.
pub fn scrim(painter: &egui::Painter, rect: Rect, strength: f32) {
    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    painter.add(gradient_polygon(&corners, |p| {
        if p.y <= rect.center().y { Color32::TRANSPARENT } else { Color32::from_black_alpha((255.0 * strength) as u8) }
    }));
}
