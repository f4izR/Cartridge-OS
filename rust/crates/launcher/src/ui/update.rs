//! The update button beside Settings, and the panel behind it.

use super::modals::{Modal, Outcome};
use super::music::label;
use super::widgets::{glyph_button, ButtonStyle, Kit};
use super::{fonts, Cmd};
use crate::model::Model;
use crate::services::{theme, updates};
use cartridge_core::updates::UpdateState;
use egui::{vec2, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use std::f32::consts::{FRAC_PI_2, TAU};

const DOWNLOAD: &str = "\u{E896}";
const RESTART: &str = "\u{E777}";

/// How much is there, once known.
fn fraction(done: u64, total: u64) -> Option<f32> {
    (total > 0).then(|| (done as f64 / total as f64).min(1.0) as f32)
}

/// Shown only while there is something to say. Returns the panel to open.
pub fn button(ui: &mut Ui, rect: Rect, k: f32, model: &Model) -> Option<Modal> {
    let accent = model.theme.accent;
    let (glyph, color, hint) = match &model.update_state {
        UpdateState::Idle => return None,
        UpdateState::Downloading { done, total, .. } => {
            let part = fraction(*done, *total);
            progress_ring(ui.painter(), rect.center(), 16.0 * k, part.unwrap_or(0.0), accent);
            (DOWNLOAD, theme::TEXT, part.map_or("Downloading an update".into(), |p| format!("Downloading an update, {:.0}%", p * 100.0)))
        }
        UpdateState::Ready { version } => (RESTART, accent, format!("Restart to update to {version}")),
        UpdateState::Failed { .. } => (DOWNLOAD, theme::ERROR, "The update didn't work".into()),
    };
    let size = if glyph == DOWNLOAD { 14.0 } else { 18.0 };
    glyph_button(ui, "update", rect, glyph, size * k, color, Some(theme::PILL)).on_hover_text(hint).clicked().then_some(Modal::Update)
}

fn progress_ring(painter: &Painter, centre: Pos2, radius: f32, part: f32, color: egui::Color32) {
    painter.circle_stroke(centre, radius, Stroke::new(2.0_f32, theme::BORDER));
    let steps = (part * 48.0).ceil() as usize;
    let at = |i: usize| centre + radius * Vec2::angled(TAU * part * i as f32 / steps.max(1) as f32 - FRAC_PI_2);
    if steps > 0 {
        painter.line((0..=steps).map(at).collect(), Stroke::new(2.0_f32, color));
    }
}

pub fn show(ui: &mut Ui, kit: &mut Kit, model: &mut Model, commands: &mut Vec<Cmd>) -> Outcome {
    let title = |ui: &mut Ui, text: &str| {
        ui.label(egui::RichText::new(text).font(fonts::semibold(22.0)).color(theme::TEXT));
        ui.add_space(12.0);
    };
    let mut outcome = Outcome::Keep;
    match model.update_state.clone() {
        UpdateState::Idle => return Outcome::Close,
        UpdateState::Downloading { version, done, total } => {
            title(ui, "Downloading an update");
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
            ui.painter().rect_filled(bar, 4.0, theme::BORDER);
            let part = fraction(done, total);
            if let Some(part) = part.filter(|p| *p > 0.0) {
                let filled = Rect::from_min_size(bar.min, vec2((bar.width() * part).max(8.0), bar.height()));
                ui.painter().rect_filled(filled, 4.0, model.theme.accent);
            }
            ui.add_space(12.0);
            label(ui, &progress_text(&version, done, total), 14.5, theme::TEXT_SECONDARY);
            ui.add_space(4.0);
            label(ui, "You can keep using Cartridge OS meanwhile.", 14.5, theme::TEXT_SECONDARY);
            ui.add_space(20.0);
            if kit.button(ui, "Close", ButtonStyle::Secondary) {
                outcome = Outcome::Close;
            }
        }
        UpdateState::Ready { version } => {
            title(ui, &format!("Cartridge OS {version} is ready"));
            label(ui, "Restart now to update, which takes a few seconds. Or restart later: it then updates by itself the next time you open Cartridge OS.", 14.5, theme::TEXT_SECONDARY);
            let playing = model.running_title.is_some();
            if playing {
                ui.add_space(8.0);
                label(ui, "Close your game first to restart now.", 14.5, theme::TEXT);
            }
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                // First, so that it has the focus: this can pop up while someone is pressing buttons.
                if kit.button(ui, "Restart later", ButtonStyle::Secondary) {
                    outcome = Outcome::Close;
                }
                if !playing && kit.button(ui, "Restart now", ButtonStyle::Primary) {
                    commands.push(Cmd::RestartToUpdate);
                    outcome = Outcome::Close;
                }
            });
        }
        UpdateState::Failed { version, message, .. } => {
            title(ui, "The update didn't work");
            label(ui, &format!("Version {version}: {message}. Cartridge OS keeps working as it is."), 14.5, theme::TEXT_SECONDARY);
            ui.add_space(20.0);
            ui.horizontal(|ui| {
                if kit.button(ui, "Try again", ButtonStyle::Primary) {
                    updates::download(model.ui.clone());
                }
                if kit.button(ui, "Close", ButtonStyle::Secondary) {
                    outcome = Outcome::Close;
                }
            });
        }
    }
    outcome
}

fn progress_text(version: &str, done: u64, total: u64) -> String {
    let megabytes = |bytes: u64| bytes as f64 / 1_000_000.0;
    match fraction(done, total) {
        Some(part) => format!("Version {version}: {:.0}% ({:.1} of {:.1} MB)", part * 100.0, megabytes(done), megabytes(total)),
        None if done > 0 => format!("Version {version}: {:.1} MB", megabytes(done)),
        None => "Starting…".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_far_it_is() {
        assert_eq!(progress_text("", 0, 0), "Starting…");
        assert_eq!(progress_text("2.0.0", 11_600_000, 46_400_000), "Version 2.0.0: 25% (11.6 of 46.4 MB)");
        assert_eq!(progress_text("2.0.0", 1_000_000, 0), "Version 2.0.0: 1.0 MB");
        assert_eq!(fraction(5, 4), Some(1.0));
    }
}
