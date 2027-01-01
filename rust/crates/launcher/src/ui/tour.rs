//! The welcome tour for new users: what the buttons do and where things are. Names the buttons of whatever is
//! in the user's hands at that moment.

use super::modals::Outcome;
use super::splash::embedded;
use super::widgets::{ease_out_cubic, lerp_color, UNIT};
use super::{fonts, header};
use crate::input::Action;
use crate::model::Model;
use crate::services::theme;
use egui::{pos2, vec2, Align2, Color32, Context, CursorIcon, Id, Order, Painter, Rect, Sense, TextureHandle, Ui, Vec2};
use std::time::Instant;

const PAGES: usize = 6;
const SLIDE: f32 = 0.34;

pub struct Tour {
    page: usize,
    turned: Instant,
    forward: bool,
    done: bool,
    mark: Option<TextureHandle>,
}

impl Tour {
    pub fn new() -> Self {
        Self { page: 0, turned: Instant::now(), forward: true, done: false, mark: None }
    }

    fn turn(&mut self, forward: bool) {
        let next = if forward { self.page + 1 } else { self.page.saturating_sub(1) };
        if next == PAGES {
            self.done = true;
        } else if next != self.page {
            (self.page, self.turned, self.forward) = (next, Instant::now(), forward);
        }
    }

    /// Everything belongs to the tour until it is over.
    pub fn handle(&mut self, action: Action) {
        match action {
            Action::Confirm | Action::Right => self.turn(true),
            Action::Back | Action::Left => self.turn(false),
            Action::Secondary => self.done = true,
            _ => {}
        }
    }

    pub fn show(&mut self, ctx: &Context, model: &Model, shown: f32) -> Outcome {
        let screen = ctx.content_rect();
        let k = (screen.height() / 1080.0).min(screen.width() / 1700.0).clamp(0.6, 1.2);
        let mark = self.mark.get_or_insert_with(|| embedded(ctx, "app-icon", super::splash::MARK)).clone();
        let area = egui::Area::new(Id::new("modal")).order(Order::Foreground).fixed_pos(screen.min).constrain(false);
        area.show(ctx, |ui| {
            ui.set_opacity(shown);
            ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(screen, 0.0, lerp_color(Color32::TRANSPARENT, Color32::from_black_alpha(0xEC), shown));

            let t = ease_out_cubic(self.turned.elapsed().as_secs_f32() / SLIDE);
            if t < 1.0 {
                ui.ctx().request_repaint();
            }
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(t);
            let from = if self.forward { 90.0 } else { -90.0 } * (1.0 - t) * k;
            let centre = screen.center() + vec2(from, -40.0 * k);
            self.page(&painter, model, &mark, centre, k);

            for i in 0..PAGES {
                let on = ui.ctx().animate_bool_with_time(ui.id().with(("dot", i)), i == self.page, 0.2);
                let at = pos2(screen.center().x + (i as f32 - (PAGES - 1) as f32 / 2.0) * 22.0 * k, screen.bottom() - 150.0 * k);
                ui.painter().circle_filled(at, (4.0 + 2.0 * on) * k, lerp_color(theme::BORDER, model.theme.accent, on));
            }
            self.buttons(ui, model, screen, k);
            if self.done { Outcome::Close } else { Outcome::Keep }
        })
        .inner
    }

    fn buttons(&mut self, ui: &mut Ui, model: &Model, screen: Rect, k: f32) {
        let next = if self.page + 1 == PAGES { "Start" } else { "Next" };
        let y = screen.bottom() - 86.0 * k;
        let mut choices = vec![(model.label(Action::Confirm), next, 0)];
        if self.page > 0 {
            choices.push((model.label(Action::Back), "Back", 1));
        }
        if self.page + 1 < PAGES {
            choices.push((model.label(Action::Secondary), "Skip", 2));
        }
        let widths: Vec<f32> = choices.iter().map(|(key, text, _)| header::hint_width(ui.painter(), key, text, k * 1.1)).collect();
        let mut x = screen.center().x + (widths.iter().sum::<f32>() + 36.0 * k * (widths.len() - 1) as f32) / 2.0;
        for ((key, text, what), width) in choices.into_iter().zip(widths).rev() {
            header::hint(ui.painter(), pos2(x, y), key, text, k * 1.1);
            let place = Rect::from_min_max(pos2(x - width, y - 22.0 * k), pos2(x, y + 22.0 * k));
            if ui.interact(place.expand(6.0), ui.id().with(text), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                match what {
                    0 => self.turn(true),
                    1 => self.turn(false),
                    _ => self.done = true,
                }
            }
            x -= width + 36.0 * k;
        }
    }

    fn page(&self, painter: &Painter, model: &Model, mark: &TextureHandle, centre: egui::Pos2, k: f32) {
        let label = |action| model.label(action);
        let pad = model.controller_connected();
        let heading = |y: f32, title: &str, text: &str| {
            painter.text(centre + vec2(0.0, y) * k, Align2::CENTER_CENTER, title, fonts::bold(44.0 * k), Color32::WHITE);
            let text = super::widgets::elided(painter, text, fonts::regular(20.0 * k), theme::TEXT_SECONDARY, 860.0 * k, 3);
            painter.galley(centre + vec2(0.0, y + 42.0) * k - vec2(text.size().x / 2.0, 0.0), text, theme::TEXT_SECONDARY);
        };
        let picture = |y: f32, size: f32| {
            painter.image(mark.id(), Rect::from_center_size(centre + vec2(0.0, y) * k, Vec2::splat(size * k)), UNIT, Color32::WHITE);
        };
        match self.page {
            0 => {
                picture(-150.0, 260.0);
                heading(50.0, "Welcome to Cartridge OS", "All your PC games on one screen, made for the couch. Here is how it works, in a minute.");
            }
            1 => {
                heading(-270.0, "Getting around", if pad { "These are the buttons on your controller." } else { "Connect a controller any time. The hints then change to its buttons." });
                keys(painter, centre, k, &[
                    (if pad { "D-pad" } else { "Arrows" }, "Move between games, menus and settings"),
                    (label(Action::Confirm), "Start the game you are on"),
                    (label(Action::Back), "Go back"),
                    (&format!("{}  {}", label(Action::PreviousTab), label(Action::NextTab)), "Home, Recently Played and Library"),
                    (label(Action::ToggleSettings), "Settings"),
                ]);
            }
            2 => {
                heading(-270.0, "On Home", "Your games are in one row, with everything else a button away.");
                keys(painter, centre, k, &[
                    ("▼", "About the game: your achievements, updates, pictures and trailers"),
                    (&format!("{}  {}", label(Action::First), label(Action::Last)), "The first and the last game"),
                    (label(Action::Music), "Your music, from Spotify or YouTube Music"),
                    (if pad { "RS" } else { "P  N" }, "The song before and the next one"),
                    (label(Action::Voice), "Discord voice channels"),
                ]);
            }
            3 => {
                heading(-270.0, "While you play", "Cartridge OS waits behind your game.");
                keys(painter, centre, k, &[
                    (if pad { label(Action::Power) } else { "Ctrl+Shift+O" }, "In a game: a small menu to go back to Cartridge OS or close the game"),
                    (if pad { label(Action::Power) } else { "F4" }, if pad { "On the desktop: opens Cartridge OS" } else { "The Power menu: back to the desktop, or shut down" }),
                    (if pad { "RS" } else { "Mouse" }, if pad { "Moves the mouse outside Home, and the right trigger clicks" } else { "Works everywhere too" }),
                ]);
            }
            4 => {
                let count = model.library.games.len();
                let found = match count {
                    0 => "Looking for your games…".to_owned(),
                    1 => "1 game found so far".to_owned(),
                    _ => format!("{count} games found so far"),
                };
                heading(-190.0, "Your games", &found);
                let lines = [
                    "Steam, Epic, GOG, Ubisoft, EA, Battle.net and Riot are checked by themselves, now and every 15 minutes.",
                    "Something missing? Settings, under Library, can search a folder or add any program.",
                    "Covers, descriptions and updates come from the web. Your library itself stays on this PC.",
                ];
                for (i, line) in lines.into_iter().enumerate() {
                    let text = super::widgets::elided(painter, line, fonts::regular(19.0 * k), theme::TEXT, 820.0 * k, 2);
                    let at = centre + vec2(-400.0, -60.0 + 76.0 * i as f32) * k;
                    painter.circle_filled(at + vec2(0.0, 13.0) * k, 5.0 * k, model.theme.accent);
                    painter.galley(at + vec2(24.0, 0.0) * k, text, theme::TEXT);
                }
            }
            _ => {
                picture(-150.0, 220.0);
                heading(40.0, "Push it in. Switch it on. Play.", "You can take this tour again in Settings, under General.");
            }
        }
    }
}

/// Button names with what they do, one under the other.
fn keys(painter: &Painter, centre: egui::Pos2, k: f32, rows: &[(&str, &str)]) {
    for (i, (key, text)) in rows.iter().enumerate() {
        let y = centre.y + (-120.0 + 66.0 * i as f32) * k;
        let x = centre.x - 190.0 * k;
        let width = header::keycap_width(painter, key, 1.35 * k);
        header::keycap(painter, pos2(x - width, y), key, 1.35 * k);
        painter.text(pos2(x + 28.0 * k, y), Align2::LEFT_CENTER, *text, fonts::regular(20.0 * k), theme::TEXT);
    }
}
