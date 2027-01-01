//! Something long to read or look through: one announcement, or all achievements of a game. The D-pad and
//! the right stick scroll it.

use super::covers::Covers;
use super::music::square_picture;
use super::widgets::{drawable, text_elided};
use super::fonts;
use crate::input::Action;
use crate::model::Model;
use crate::services::theme;
use cartridge_core::steam_stats::Achievement;
use egui::{pos2, vec2, Align2, Color32, Rect, RichText, Sense, Ui, Vec2};

pub const WIDTH: f32 = 780.0;
const STEP: f32 = 140.0;
const ROW: f32 = 72.0;

pub enum Content {
    Text(String),
    Achievements(Vec<Achievement>, Covers),
}

pub struct Reader {
    title: String,
    note: String,
    content: Content,
    scroll: f32,
}

impl Reader {
    pub fn new(title: impl Into<String>, note: impl Into<String>, content: Content) -> Self {
        Self { title: title.into(), note: note.into(), content, scroll: 0.0 }
    }

    /// True if it used the button.
    pub fn handle(&mut self, action: Action) -> bool {
        match action {
            Action::Up => self.scroll += STEP,
            Action::Down => self.scroll -= STEP,
            _ => return false,
        }
        true
    }

    pub fn push(&mut self, y: f32) {
        self.scroll += y * 30.0;
    }

    pub fn show(&mut self, ui: &mut Ui, model: &Model) {
        ui.label(RichText::new(drawable(&self.title)).font(fonts::semibold(24.0)).color(theme::TEXT));
        ui.add_space(4.0);
        ui.label(RichText::new(&self.note).font(fonts::regular(14.5)).color(theme::TEXT_SECONDARY));
        ui.add_space(18.0);
        let most = (ui.ctx().content_rect().height() - 300.0).clamp(160.0, 640.0);
        let by = std::mem::take(&mut self.scroll);
        egui::ScrollArea::vertical().max_height(most).auto_shrink([false, true]).show(ui, |ui| {
            ui.set_width(ui.available_width() - 14.0);
            if by != 0.0 {
                ui.scroll_with_delta(vec2(0.0, by));
            }
            match &self.content {
                Content::Text(text) => {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for paragraph in text.split("\n") {
                        if paragraph.is_empty() {
                            ui.add_space(12.0);
                        } else {
                            ui.label(RichText::new(drawable(paragraph)).font(fonts::regular(16.0)).color(theme::TEXT_SECONDARY).line_height(Some(24.0)));
                            ui.add_space(4.0);
                        }
                    }
                }
                Content::Achievements(list, covers) => {
                    for achievement in list {
                        achievement_row(ui, model, covers, achievement);
                    }
                }
            }
        });
    }
}

fn achievement_row(ui: &mut Ui, model: &Model, covers: &Covers, achievement: &Achievement) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    // Only ask for the icons that are on screen.
    if !ui.is_rect_visible(rect) {
        return;
    }
    let icon = Rect::from_center_size(rect.left_center() + vec2(26.0, 0.0), Vec2::splat(52.0));
    achievement_icon(ui, model, covers, achievement, icon, 10.0);
    let unlocked = achievement.unlocked.is_some();
    let (name, about) = described(achievement);
    let left = icon.right() + 16.0;
    let width = rect.right() - 130.0 - left;
    let color = if unlocked { theme::TEXT } else { theme::TEXT_SECONDARY };
    text_elided(ui.painter(), pos2(left, rect.center().y - 11.0), Align2::LEFT_CENTER, name, fonts::semibold(16.0), color, width);
    text_elided(ui.painter(), pos2(left, rect.center().y + 12.0), Align2::LEFT_CENTER, about, fonts::regular(14.0), theme::TEXT_SECONDARY, width);
    if let Some(at) = achievement.unlocked {
        ui.painter().text(rect.right_center(), Align2::RIGHT_CENTER, day(at), fonts::regular(14.0), theme::TEXT_SECONDARY);
    }
}

/// Without giving away the secret ones.
pub fn described(achievement: &Achievement) -> (&str, &str) {
    let secret = achievement.hidden && achievement.unlocked.is_none();
    (&achievement.name, if secret { "Hidden until you unlock it" } else { &achievement.about })
}

pub fn achievement_icon(ui: &Ui, model: &Model, covers: &Covers, achievement: &Achievement, rect: Rect, radius: f32) {
    let painter = ui.painter();
    match achievement.icon.as_ref().and_then(|url| covers.get(ui.ctx(), model, url)) {
        Some(picture) => square_picture(painter, picture, rect, radius),
        None => drop(painter.rect_filled(rect, radius, theme::HOVER)),
    }
    if achievement.unlocked.is_none() {
        painter.rect_filled(rect, radius, Color32::from_black_alpha(0xB0));
        painter.text(rect.center(), Align2::CENTER_CENTER, "\u{E72E}", fonts::icon(rect.width() * 0.32), theme::TEXT_SOFT);
    }
}

/// `5 Dec 2024`
pub fn day(seconds: i64) -> String {
    chrono::DateTime::from_timestamp(seconds, 0).map_or_else(String::new, |at| at.with_timezone(&chrono::Local).format("%-d %b %Y").to_string())
}
