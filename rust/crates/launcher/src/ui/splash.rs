//! The startup animation: the cartridge draws itself, drops into the console, lights up, and then sits
//! beside the name.

use super::widgets::{ease_out_cubic, gradient_polygon, lerp_color, UNIT};
use super::logo;
use crate::services::artwork_cache;
use egui::{pos2, vec2, Color32, Context, Painter, Rect, Shape, TextureHandle};
use std::time::Instant;

pub const SIZE: (f64, f64) = (560.0, 360.0);
/// Part of the program, since the "Updating" screen runs from a copy of it that has no other files around.
pub const MARK: &[u8] = include_bytes!("../../../../../src/CartridgeOS.Launcher/Assets/app-icon.png");
const WORDMARK: &[u8] = include_bytes!("../../../../../src/CartridgeOS.Launcher/Assets/wordmark.png");
const BACKGROUND: Color32 = Color32::from_rgb(0x0A, 0x0B, 0x0D);
/// When the cartridge lands in the console.
const LANDS: f32 = 1.25;
/// When it comes back out to sit beside the name.
const LEAVES: f32 = 1.75;
const LENGTH: f32 = 2.9;

#[derive(Default)]
pub struct Splash {
    started: Option<Instant>,
    /// The cartridge and the name.
    pictures: Option<[TextureHandle; 2]>,
    landed: bool,
}

/// How far an animation starting at `from` seconds and lasting `length` has come.
fn phase(now: f32, from: f32, length: f32) -> f32 {
    ((now - from) / length).clamp(0.0, 1.0)
}

fn ease_in_out(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[derive(Debug, PartialEq)]
pub enum Event {
    None,
    /// The cartridge just clicked into place.
    Landed,
    Done,
}

impl Splash {
    pub fn show(&mut self, ctx: &Context) -> Event {
        let pictures = self.pictures.get_or_insert_with(|| [embedded(ctx, "mark", MARK), embedded(ctx, "wordmark", WORDMARK)]);
        let now = self.started.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
        ctx.request_repaint();
        let screen = ctx.content_rect();
        let painter = ctx.layer_painter(egui::LayerId::background());
        painter.rect_filled(screen, 0.0, BACKGROUND);
        paint(&painter, screen, now, pictures);

        if now >= LENGTH {
            Event::Done
        } else if now >= LANDS && !std::mem::replace(&mut self.landed, true) {
            Event::Landed
        } else {
            Event::None
        }
    }
}

pub fn embedded(ctx: &Context, name: &str, png: &[u8]) -> TextureHandle {
    let image = image::load_from_memory(png).map(|i| artwork_cache::to_color_image(i.into_rgba8())).unwrap_or_default();
    let options = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
    ctx.load_texture(name, image, options)
}

fn paint(painter: &Painter, screen: Rect, now: f32, pictures: &[TextureHandle; 2]) {
    let [cartridge, name] = pictures;
    let centre = screen.center();
    let white = |alpha: f32| Color32::WHITE.gamma_multiply(alpha);

    // In the console: its slot is at `slot`, and the cartridge's shoulders rest on it.
    const LARGE: f32 = 150.0;
    let slot = centre.y + 70.0;
    let resting = slot - logo::SHOULDER / logo::UNITS * LARGE;
    let falling = phase(now, LANDS - 0.3, 0.3);
    // It goes in a little too far and springs back.
    let give = if now > LANDS { 5.0 * (-(now - LANDS) * 14.0).exp() * ((now - LANDS) * 40.0).cos() } else { 0.0 };
    let top = resting - 88.0 * (1.0 - falling * falling) + give;

    // Beside the name.
    const SMALL: f32 = 104.0;
    const GAP: f32 = 18.0;
    const NAME: f32 = 300.0;
    let (inset, width) = (logo::LEFT / logo::UNITS * SMALL, (logo::RIGHT - logo::LEFT) / logo::UNITS * SMALL);
    let left = centre.x - (width + GAP + NAME) / 2.0;
    let leaving = ease_in_out(phase(now, LEAVES, 0.5));

    let start = Rect::from_min_size(pos2(centre.x - LARGE / 2.0, top), vec2(LARGE, LARGE));
    let end = Rect::from_min_size(pos2(left - inset, centre.y - SMALL / 2.0), vec2(SMALL, SMALL));
    let place = Rect::from_min_max(start.min.lerp(end.min, leaving), start.max.lerp(end.max, leaving));

    let lit = phase(now, LANDS, 0.12);
    let flare = lit * (1.0 - 0.55 * phase(now, LANDS + 0.12, 0.5)) * (1.0 - 0.6 * leaving);
    glow(painter, place.center(), 190.0, logo::GLOW.gamma_multiply(0.55 * flare));
    console(painter, pos2(centre.x, slot), ease_out_cubic(phase(now, 0.45, 0.4)) * (1.0 - phase(now, LEAVES, 0.3)), lit);

    // What is below the slot is inside the console, until it has gone.
    let edge = slot + 2.0 + 130.0 * phase(now, LEAVES, 0.35);
    let above = painter.with_clip_rect(Rect::from_min_max(screen.min, pos2(screen.right(), edge)));
    let solid = phase(now, 0.6, 0.3);
    let mut line = above.clone();
    line.multiply_opacity(1.0 - solid);
    logo::trace(&line, place, ease_in_out(phase(now, 0.0, 0.7)));
    if solid > 0.0 {
        above.image(cartridge.id(), place, UNIT, white(solid));
    }

    let shown = ease_out_cubic(phase(now, LEAVES + 0.4, 0.4));
    if shown > 0.0 {
        let size = name.size_vec2() * (NAME / name.size_vec2().x);
        let at = pos2(left + width + GAP - 10.0 * (1.0 - shown), centre.y - size.y * 0.52);
        painter.image(name.id(), Rect::from_min_size(at, size), UNIT, white(shown));
    }
}

/// The box the cartridge goes into, seen from slightly above. `slot` is the middle of its opening.
fn console(painter: &Painter, slot: egui::Pos2, shown: f32, lit: f32) {
    if shown <= 0.0 {
        return;
    }
    let mut painter = painter.clone();
    painter.multiply_opacity(shown);
    let slot = slot + vec2(0.0, 14.0 * (1.0 - shown));
    let at = |x: f32, y: f32| slot + vec2(x, y);
    let lid = [at(-112.0, -8.0), at(112.0, -8.0), at(126.0, 10.0), at(-126.0, 10.0)];
    painter.add(Shape::convex_polygon(lid.to_vec(), Color32::from_rgb(0x5C, 0x60, 0x6D), egui::Stroke::NONE));
    let front = Rect::from_min_max(at(-126.0, 10.0), at(126.0, 46.0));
    painter.rect_filled(front, egui::CornerRadius { nw: 0, ne: 0, sw: 6, se: 6 }, Color32::from_rgb(0x3D, 0x40, 0x4A));
    painter.rect_filled(Rect::from_center_size(slot, vec2(124.0, 9.0)), 3.0, BACKGROUND);
    let lamp = Rect::from_min_size(at(-108.0, 26.0), vec2(24.0, 5.0));
    glow(&painter, lamp.center(), 30.0, logo::GLOW.gamma_multiply(0.6 * lit));
    painter.rect_filled(lamp, 2.5, lerp_color(Color32::from_rgb(0x22, 0x24, 0x2B), logo::PINK, lit));
}

/// A soft round light, strongest in the middle.
fn glow(painter: &Painter, centre: egui::Pos2, radius: f32, color: Color32) {
    // Several rings, because one straight fade shows its edge.
    const RINGS: [(f32, f32); 5] = [(0.0, 1.0), (0.25, 0.72), (0.5, 0.35), (0.75, 0.1), (1.0, 0.0)];
    const SIDES: u32 = 48;
    let mut mesh = egui::Mesh::default();
    for (distance, strength) in RINGS {
        for side in 0..SIDES {
            let angle = side as f32 / SIDES as f32 * std::f32::consts::TAU;
            mesh.colored_vertex(centre + egui::Vec2::angled(angle) * radius * distance, color.gamma_multiply(strength));
        }
    }
    for ring in 0..RINGS.len() as u32 - 1 {
        for side in 0..SIDES {
            let (a, b) = (ring * SIDES + side, ring * SIDES + (side + 1) % SIDES);
            mesh.add_triangle(a, b, a + SIDES);
            mesh.add_triangle(b, b + SIDES, a + SIDES);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Darkens the bottom of a full-screen picture so text on it stays readable.
pub fn scrim(painter: &egui::Painter, rect: Rect, strength: f32) {
    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    painter.add(gradient_polygon(&corners, |p| {
        if p.y <= rect.center().y { Color32::TRANSPARENT } else { Color32::from_black_alpha((255.0 * strength) as u8) }
    }));
}
