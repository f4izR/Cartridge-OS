//! The Cartridge OS mark, drawn stroke by stroke for the splash screen. Coordinates are those of the
//! original 95x130 artwork.

use super::widgets::{gradient_polygon, lerp_color};
use egui::epaint::{PathShape, PathStroke};
use egui::{pos2, Color32, Painter, Pos2, Rect, Shape, Vec2};

pub const SIZE: Vec2 = Vec2::new(95.0, 130.0);
pub const LIGHT: Color32 = Color32::from_rgb(0x60, 0xEF, 0xFF);
pub const DEEP: Color32 = Color32::from_rgb(0x00, 0xA8, 0xE8);
const HOUSING: Color32 = Color32::from_rgb(0x12, 0x32, 0x4A);

/// How far each part has been drawn, 0 to 1.
#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub shell: f32,
    pub lines: [f32; 2],
    pub diamond: f32,
    pub housing: f32,
    pub fill: f32,
}

enum Seg {
    Line(Pos2),
    Quad(Pos2, Pos2),
    Cubic(Pos2, Pos2, Pos2),
}
use Seg::{Cubic, Line, Quad};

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
            Cubic(a, b, to) => points.extend((1..=STEPS).map(|i| {
                let (t, a, b, to) = (i as f32 / STEPS as f32, a.to_vec2(), b.to_vec2(), to.to_vec2());
                let u = 1.0 - t;
                (from * u * u * u + a * 3.0 * u * u * t + b * 3.0 * u * t * t + to * t * t * t).to_pos2()
            })),
        }
    }
    points
}

fn housing() -> Vec<Pos2> {
    flatten(pos2(15., 25.), &[
        Quad(pos2(25., 10.), pos2(50., 15.)),
        Line(pos2(75., 25.)),
        Quad(pos2(90., 32.), pos2(85., 55.)),
        Line(pos2(75., 95.)),
        Quad(pos2(70., 115.), pos2(50., 115.)),
        Line(pos2(20., 110.)),
        Quad(pos2(10., 105.), pos2(15., 85.)),
        Line(pos2(15., 25.)),
    ])
}

fn shell() -> Vec<Pos2> {
    flatten(pos2(35., 15.), &[
        Line(pos2(75., 35.)),
        Cubic(pos2(105., 55.), pos2(105., 75.), pos2(75., 95.)),
        Line(pos2(35., 115.)),
        Cubic(pos2(20., 122.), pos2(10., 110.), pos2(10., 95.)),
        Line(pos2(10., 35.)),
        Cubic(pos2(10., 20.), pos2(20., 8.), pos2(35., 15.)),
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

pub fn paint(painter: &Painter, origin: Pos2, scale: f32, progress: Progress) {
    let place = |p: Pos2| origin + p.to_vec2() * scale;
    let bounds = Rect::from_min_size(origin, SIZE * scale);
    let gradient = move |p: Pos2| {
        let at = (p - bounds.min) / bounds.size();
        lerp_color(LIGHT, DEEP, (at.x + at.y) / 2.0)
    };
    let stroke = |points: Vec<Pos2>, width: f32, alpha: f32| {
        let ends = [points[0], points[points.len() - 1]];
        let color = PathStroke::new_uv(width * scale, move |_, p| gradient(p).gamma_multiply(alpha));
        painter.add(Shape::Path(PathShape { points, closed: false, fill: Color32::TRANSPARENT, stroke: color }));
        if alpha >= 1.0 {
            for end in ends {
                painter.circle_filled(end, width * scale / 2.0, gradient(end));
            }
        }
    };
    let filled = |points: Vec<Pos2>, color: &dyn Fn(Pos2) -> Color32| {
        painter.add(gradient_polygon(&points.into_iter().map(place).collect::<Vec<_>>(), color));
    };

    filled(housing(), &|_| HOUSING.gamma_multiply(progress.housing));
    if progress.shell > 0.0 {
        let trace: Vec<Pos2> = part(&shell(), progress.shell).into_iter().map(place).collect();
        // Stacked wide strokes stand in for a blur.
        for (width, alpha) in [(40.0, 0.05), (31.0, 0.08), (23.0, 0.12), (17.0, 0.2)] {
            stroke(trace.clone(), width, alpha);
        }
        stroke(trace, 12.0, 1.0);
    }
    let lines = [[pos2(42., 42.), pos2(68., 88.)], [pos2(68., 42.), pos2(42., 88.)]];
    for (line, t) in lines.into_iter().zip(progress.lines).filter(|(_, t)| *t > 0.0) {
        stroke(part(&line, t).into_iter().map(place).collect(), 4.0, 1.0);
    }
    if progress.diamond > 0.0 {
        let diamond = [pos2(55., 38.), pos2(75., 65.), pos2(55., 92.), pos2(35., 65.), pos2(55., 38.)];
        stroke(part(&diamond, progress.diamond).into_iter().map(place).collect(), 3.0, 0.6);
    }
    filled(shell(), &|p| gradient(p).gamma_multiply(progress.fill));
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
        for outline in [shell(), housing()] {
            assert!(outline[0].distance(outline[outline.len() - 1]) < 0.01);
        }
    }
}
