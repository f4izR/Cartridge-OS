//! Slow white specks drifting up behind the Library and Recently Played screens.

use egui::{pos2, Color32, Painter, Rect};
use std::time::Duration;

const COUNT: u32 = 150;

/// Every speck's path follows from its number and the clock, so there is nothing to store or update.
pub fn show(painter: &Painter, rect: Rect, time: f64) {
    for i in 0..COUNT {
        let size = 1.5 + 2.5 * noise(i, 0);
        let opacity = 0.1 + 0.35 * noise(i, 1);
        let seconds = 35.0 + 25.0 * noise(i, 2) as f64;
        let progress = time / seconds + noise(i, 3) as f64;
        let trip = progress.floor();
        // A new column on every trip.
        let x = rect.left() + rect.width() * noise(i, 4 + trip as u32);
        let y = rect.bottom() - (rect.height() + size) * (progress - trip) as f32;
        painter.circle_filled(pos2(x, y), size / 2.0, Color32::WHITE.gamma_multiply(opacity));
    }
    painter.ctx().request_repaint_after(Duration::from_millis(33));
}

/// A repeatable number in 0..1.
fn noise(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / (1 << 24) as f32
}

#[cfg(test)]
mod tests {
    #[test]
    fn noise_is_spread_out() {
        let values: Vec<f32> = (0..1000).map(|i| super::noise(i, 4)).collect();
        assert!(values.iter().all(|v| (0.0..1.0).contains(v)));
        let mean = values.iter().sum::<f32>() / 1000.0;
        assert!((0.45..0.55).contains(&mean), "{mean}");
    }
}
