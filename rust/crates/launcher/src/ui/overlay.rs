//! The small panel over a running game.

use super::icons::Icons;
use super::nav::{Dir, Nav};
use super::widgets::{ButtonStyle, Kit};
use super::{fonts, text_run, Cmd};
use crate::input::Action;
use crate::model::Model;
use crate::services::theme;
use egui::{vec2, Context, Sense, Stroke};

pub const WIDTH: f32 = 300.0;

pub struct Overlay {
    nav: Nav,
    icons: Icons,
    /// How tall the contents turned out, in points.
    pub height: f32,
}

impl Overlay {
    pub fn new() -> Self {
        let mut nav = Nav::default();
        nav.keys_used(); // opened with a key or a button, never with the mouse
        Self { nav, icons: Icons::default(), height: 0.0 }
    }

    /// False when the overlay should close.
    pub fn handle(&mut self, action: Action) -> bool {
        match action {
            Action::Up => {
                self.nav.go(Dir::Up);
            }
            Action::Down => {
                self.nav.go(Dir::Down);
            }
            Action::Confirm => self.nav.confirm(),
            Action::Back | Action::Power => return false,
            _ => {}
        }
        true
    }

    pub fn show(&mut self, ctx: &Context, model: &Model) -> Option<Cmd> {
        let mut command = None;
        self.nav.begin(0);
        let frame = egui::Frame::new().fill(theme::RAISED).stroke(Stroke::new(1.0_f32, theme::BORDER)).inner_margin(18);
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let label = |ui: &mut egui::Ui, text: &str, font, color| ui.label(egui::RichText::new(text).font(font).color(color));
            label(ui, "Now Playing", fonts::semibold(12.0), theme::TEXT_SECONDARY);
            ui.add_space(2.0);
            label(ui, model.running_title.as_deref().unwrap_or("Game"), fonts::bold(18.0), theme::TEXT);
            ui.add_space(14.0);
            if model.cursor_locked {
                let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), Sense::hover());
                let accent = model.theme.accent;
                text_run(ui.painter(), line.left_top() + vec2(0.0, 8.0), &[
                    ("\u{E72E}", fonts::icon(11.0), accent),
                    ("  Cursor Locked", fonts::regular(11.0), accent),
                ]);
            }
            let mut kit = Kit { nav: &mut self.nav, icons: &mut self.icons, theme: model.theme, text: 13.0 };
            for (text, style, chosen) in [
                ("Return to Cartridge OS", ButtonStyle::Primary, Cmd::ReturnToLauncher),
                ("Resume Game", ButtonStyle::Primary, Cmd::ResumeGame),
                ("Quit Game", ButtonStyle::Solid(theme::ERROR), Cmd::QuitGame),
            ] {
                let width = ui.available_width();
                if kit.button_sized(ui, text, style, Some(width), true) {
                    command = Some(chosen);
                }
                ui.add_space(8.0);
            }
            ui.add_space(4.0);
            let hint = format!("Ctrl+Shift+O or controller {} to toggle this overlay", model.label(Action::Power));
            ui.vertical_centered(|ui| label(ui, &hint, fonts::regular(10.0), theme::TEXT_MUTED));
            self.height = ui.min_rect().height() + 38.0;
        });
        self.nav.end();
        command
    }
}
