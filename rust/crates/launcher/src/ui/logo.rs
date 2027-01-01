//! The outline of the Cartridge OS mark, drawn stroke by stroke for the splash screen. Coordinates are
//! those of assets/logo/cartridge.svg.

use egui::epaint::PathShape;
use egui::{pos2, Color32, Painter, Pos2, Rect, Shape, Stroke};

/// The artwork is a square this wide.
pub const UNITS: f32 = 256.0;
/// Where the cartridge itself starts and ends within it.
pub const LEFT: f32 = 40.0;
pub const RIGHT: f32 = 216.0;
/// Everything below this goes into the console.
pub const SHOULDER: f32 = 184.0;
pub const PINK: Color32 = Color32::from_rgb(0xFF, 0x5C, 0xB8);
pub const GLOW: Color32 = Color32::from_rgb(0xFF, 0x14, 0x78);

enum Seg {
    Line(Pos2),
    Quad(Pos2, Pos2),
}
use Seg::{Line, Quad};

fn flatten(start: Pos2, segments: &[Seg]) -> Vec<Pos2> {
    const STEPS: usize = 16;
    let mut points = vec![start];
    for segment in segments {
        let from = points[points.len() - 1].to_vec2();
        match *segment {
            Line(to) => points.push(to),
            Quad(a, to) => points.extend((1..=STEPS).map(|i| {
                let (t, a, to) = (i as f32 / STEPS as f32, a.to_vec2(), to.to_vec2());
                let u = 1.0 - t;
                (from * u * u + a * 2.0 * u * t + to * t * t).to_pos2()
            })),
        }
    }
    points
}

fn outline() -> Vec<Pos2> {
    flatten(pos2(72., 14.), &[
        Line(pos2(184., 14.)),
        Quad(pos2(216., 14.), pos2(216., 46.)),
        Line(pos2(216., 184.)),
        Line(pos2(196., 202.)),
        Line(pos2(196., 234.)),
        Quad(pos2(196., 242.), pos2(188., 242.)),
        Line(pos2(68., 242.)),
        Quad(pos2(60., 242.), pos2(60., 234.)),
        Line(pos2(60., 202.)),
        Line(pos2(40., 184.)),
        Line(pos2(40., 46.)),
        Quad(pos2(40., 14.), pos2(72., 14.)),
    ])
}

/// The first `t` of a polyline, by length.
fn part(points: &[Pos2], t: f32) -> Vec<Pos2> {
    let length: f32 = points.windows(2).map(|p| p[0].distance(p[1])).sum();
    let mut left = length * t.clamp(0.0, 1.0);
    let mut result = vec![points[0]];
    for pair in points.windows(2) {
        let step = pair[0].distance(pair[1]);
        if step >= left {
            result.push(pair[0].lerp(pair[1], if step > 0.0 { left / step } else { 0.0 }));
            break;
        }
        left -= step;
        result.push(pair[1]);
    }
    result
}

/// The first `t` of the outline, glowing, with the artwork's square placed at `rect`.
pub fn trace(painter: &Painter, rect: Rect, t: f32) {
    if t <= 0.0 {
        return;
    }
    let scale = rect.width() / UNITS;
    let points: Vec<Pos2> = part(&outline(), t).into_iter().map(|p| rect.min + p.to_vec2() * scale).collect();
    // Stacked wide strokes stand in for a blur.
    for (width, color) in [(22.0_f32, GLOW.gamma_multiply(0.06)), (14.0, GLOW.gamma_multiply(0.12)), (8.0, GLOW.gamma_multiply(0.2)), (3.0, PINK)] {
        painter.add(Shape::Path(PathShape::line(points.clone(), Stroke::new(width, color))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traces_by_length() {
        let corner = [pos2(0., 0.), pos2(10., 0.), pos2(10., 10.)];
        assert_eq!(part(&corner, 0.75), [pos2(0., 0.), pos2(10., 0.), pos2(10., 5.)]);
        assert_eq!(part(&corner, 1.0), corner);
        assert_eq!(part(&corner, 0.0), [pos2(0., 0.), pos2(0., 0.)]);
        let outline = outline();
        assert!(outline[0].distance(outline[outline.len() - 1]) < 0.01);
    }
}
