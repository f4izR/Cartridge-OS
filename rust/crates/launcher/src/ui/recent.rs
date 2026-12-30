use super::home::{launch_zoom, tile_art};
use super::nav::Dir;
use super::widgets::{card, circle_button, elided, gradient_rect, text_elided};
use super::{fonts, particles, text_run, Cmd, State};
use crate::input::Action;
use crate::model::Model;
use crate::services::theme;
use crate::ui::icons::Icon;
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Id, Painter, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

const MAX_WIDTH: f32 = 1240.0;
const HERO_HEIGHT: f32 = 311.0;
const ROW_HEIGHT: f32 = 182.0;
const OVERVIEW_WIDTH: f32 = 300.0;
/// The hero card plus a 2x2 grid.
const SHOWN: usize = 5;

/// Where a direction leads: the hero card on top, then two rows of two.
pub fn step(recent: &[i64], selected: Option<i64>, dir: Dir) -> Option<i64> {
    let shown = recent.len().min(SHOWN);
    let at = selected.and_then(|id| recent[..shown].iter().position(|&r| r == id));
    let next = match (at, dir) {
        (None, _) => 0,
        (Some(0), Dir::Down) => 1,
        (Some(0), _) => 0,
        (Some(i), Dir::Up) if i <= 2 => 0,
        (Some(i), Dir::Up) => i - 2,
        (Some(i), Dir::Down) => i + 2,
        (Some(i), Dir::Left) => if i % 2 == 0 { i - 1 } else { i },
        (Some(i), Dir::Right) => if i % 2 == 1 { i + 1 } else { i },
    };
    // Nothing there (a short list): stay.
    recent[..shown].get(next).copied()
}

pub fn show(state: &mut State, ui: &mut Ui, model: &mut Model, commands: &mut Vec<Cmd>) {
    particles::show(ui.painter(), ui.max_rect(), ui.input(|i| i.time));
    let area = Rect::from_min_max(ui.max_rect().min + vec2(24.0, 24.0), ui.max_rect().max - vec2(24.0, 64.0));
    let recent: Vec<i64> = model.library.recent.iter().take(SHOWN).copied().collect();
    let Some((&hero, others)) = recent.split_first() else {
        let text = "No games played yet — your recently played games will show up here.";
        ui.painter().text(area.center(), Align2::CENTER_CENTER, text, fonts::regular(16.0), theme::TEXT_MUTED);
        return;
    };

    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
    egui::ScrollArea::vertical().id_salt("recent").auto_shrink(false).show(&mut ui, |ui| {
        let width = ui.available_width().min(MAX_WIDTH);
        let grid_height = 2.0 * ROW_HEIGHT + 20.0;
        let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), HERO_HEIGHT + 20.0 + grid_height + 8.0), Sense::hover());
        let body = Rect::from_min_size(pos2(all.center().x - width / 2.0, all.top() + 4.0), vec2(width, all.height()));

        let hero_rect = Rect::from_min_size(body.min, vec2(width, HERO_HEIGHT));
        hero_card(state, ui, model, hero, hero_rect, commands);

        let grid_top = hero_rect.bottom() + 20.0;
        let grid_width = width - OVERVIEW_WIDTH - 20.0;
        let cell = (grid_width - 16.0) / 2.0;
        for (i, &id) in others.iter().enumerate() {
            let corner = pos2(body.left() + (i % 2) as f32 * (cell + 16.0), grid_top + (i / 2) as f32 * (ROW_HEIGHT + 20.0));
            row(state, ui, model, id, Rect::from_min_size(corner, vec2(cell, ROW_HEIGHT)), commands);
        }
        let overview = Rect::from_min_size(pos2(body.right() - OVERVIEW_WIDTH, grid_top), vec2(OVERVIEW_WIDTH, grid_height));
        system_overview(ui.painter(), model, overview);
    });
}

/// Scales up slightly while selected. Also scrolls to it after a key press.
fn selectable(state: &mut State, ui: &mut Ui, model: &mut Model, id: i64, rect: Rect, rest: f32, commands: &mut Vec<Cmd>) -> (Rect, bool, bool) {
    let selected = model.library.selected == Some(id);
    let t = ui.ctx().animate_bool_with_time_and_easing(Id::new(("recent grow", id)), selected, 0.15, egui::emath::easing::cubic_out);
    if selected && std::mem::take(&mut state.scroll_to_selection) {
        ui.scroll_to_rect(rect.expand(20.0), None);
    }
    let response = ui.interact(rect, Id::new(("recent", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if response.double_clicked() {
        commands.push(Cmd::LaunchSelected);
    } else if response.clicked() {
        state.select(model, id);
    }
    (Rect::from_center_size(rect.center(), rect.size() * (rest + (1.0 - rest) * t)), selected, response.hovered())
}

fn hero_card(state: &mut State, ui: &mut Ui, model: &mut Model, id: i64, rect: Rect, commands: &mut Vec<Cmd>) {
    let (rect, selected, _) = selectable(state, ui, model, id, rect, 0.985, commands);
    let art = state.artwork(model, id);
    let theme = model.theme;
    let Some(tile) = model.library.get(id) else { return };
    let painter = ui.painter().clone();
    if selected {
        painter.add(gradient_rect(rect, 16.0, theme.hero.0, theme.hero.1));
        painter.rect_stroke(rect, 16.0, Stroke::new(3.0_f32, theme.accent), StrokeKind::Inside);
    } else {
        card(&painter, rect, 16.0);
    }
    let art_rect = Rect::from_min_size(rect.min + Vec2::splat(28.0), vec2(170.0, 255.0));
    tile_art(&painter, art, art_rect, 12.0, 50.0, launch_zoom(ui, id, tile.launching.is_some()));

    let left = art_rect.right() + 28.0;
    let title = elided(&painter, &tile.game.title, fonts::bold(30.0), Color32::WHITE, rect.right() - 28.0 - left, 2);
    let badge = tile.source_label();
    let badge_height = if badge.is_some() { 21.0 + 12.0 } else { 0.0 };
    let height = 16.0 + 8.0 + title.size().y + 12.0 + badge_height + 18.0 + 18.0 + 44.0;
    let mut y = rect.center().y - height / 2.0;
    painter.text(pos2(left, y), Align2::LEFT_TOP, "CONTINUE PLAYING", fonts::bold(12.0), theme::ICE);
    y += 24.0;
    let title_height = title.size().y;
    painter.galley(pos2(left, y), title, Color32::WHITE);
    y += title_height + 12.0;
    if let Some(badge) = badge {
        let text = painter.layout_no_wrap(badge.into(), fonts::bold(11.0), Color32::WHITE);
        let pill = Rect::from_min_size(pos2(left, y), vec2(text.size().x + 16.0, 21.0));
        painter.rect_filled(pill, 4.0, Color32::from_rgb(0x2A, 0x3B, 0x6B));
        painter.galley(pill.center() - text.size() / 2.0, text, Color32::WHITE);
        y += badge_height;
    }
    let last = painter.text(pos2(left, y), Align2::LEFT_TOP, tile.last_played_label(), fonts::regular(13.0), theme::ICE);
    painter.text(pos2(last.right() + 20.0, y), Align2::LEFT_TOP, tile.playtime_label(), fonts::regular(13.0), theme::ICE);
    let middle = y + 18.0 + 18.0 + 22.0;
    if circle_button(ui, &mut state.icons, &theme, "continue", pos2(left + 22.0, middle), 44.0, Icon::Play, 1.0).clicked() {
        model.library.select(id);
        commands.push(Cmd::LaunchSelected);
    }
    text_run(&painter, pos2(left + 58.0, middle), &[
        ("Press ", fonts::semibold(14.0), Color32::WHITE),
        (model.label(Action::Confirm), fonts::bold(14.0), Color32::WHITE),
        (" to Play", fonts::semibold(14.0), Color32::WHITE),
    ]);
}

fn row(state: &mut State, ui: &mut Ui, model: &mut Model, id: i64, rect: Rect, commands: &mut Vec<Cmd>) {
    let (rect, selected, hovered) = selectable(state, ui, model, id, rect, 0.97, commands);
    let art = state.artwork(model, id);
    let Some(tile) = model.library.get(id) else { return };
    let painter = ui.painter();
    let border = if selected { model.theme.mid } else { Color32::TRANSPARENT };
    painter.rect(rect, 10.0, if hovered { theme::HOVER } else { theme::RAISED }, Stroke::new(3.0_f32, border), StrokeKind::Inside);
    let art_rect = Rect::from_min_size(pos2(rect.left() + 16.0, rect.center().y - 75.0), vec2(100.0, 150.0));
    tile_art(painter, art, art_rect, 10.0, 34.0, launch_zoom(ui, id, tile.launching.is_some()));
    let left = art_rect.right() + 16.0;
    let width = rect.right() - 16.0 - 24.0 - left;
    text_elided(painter, pos2(left, rect.center().y - 1.0), Align2::LEFT_BOTTOM, &tile.game.title, fonts::semibold(16.0), theme::TEXT, width);
    painter.text(pos2(left, rect.center().y + 3.0), Align2::LEFT_TOP, tile.playtime_label(), fonts::regular(13.0), theme::TEXT_SECONDARY);
    painter.text(rect.right_center() - vec2(19.0, 0.0), Align2::RIGHT_CENTER, "\u{E76C}", fonts::icon(14.0), theme::TEXT_MUTED);
}

fn system_overview(painter: &Painter, model: &Model, rect: Rect) {
    card(painter, rect, 14.0);
    let inner = rect.shrink(20.0);
    painter.text(inner.min, Align2::LEFT_TOP, "SYSTEM OVERVIEW", fonts::bold(11.0), theme::TEXT_SECONDARY);
    let storage = &model.storage;
    let mut y = inner.top() + 31.0;
    for (glyph, color, value, label) in [
        ("\u{E7FC}", model.theme.accent, model.library.games.len().to_string(), "Games Installed".to_owned()),
        ("\u{EDA2}", theme::SUCCESS, format!("{:.0}%", storage.percent), format!("Storage Used ({})", model.storage_drive().trim_end_matches('\\'))),
        ("\u{E917}", theme::INFORMATION, model.uptime_label(), "Session Uptime".to_owned()),
    ] {
        let icon = Rect::from_min_size(pos2(inner.left(), y), Vec2::splat(36.0));
        painter.rect_filled(icon, 8.0, theme::HOVER);
        painter.text(icon.center(), Align2::CENTER_CENTER, glyph, fonts::icon(16.0), color);
        painter.text(pos2(icon.right() + 12.0, y - 3.0), Align2::LEFT_TOP, value, fonts::bold(18.0), theme::TEXT);
        painter.text(pos2(icon.right() + 12.0, y + 22.0), Align2::LEFT_TOP, label, fonts::regular(11.0), theme::TEXT_SECONDARY);
        y += 54.0;
    }
    y += 4.0;
    let size = fonts::regular(11.0);
    painter.text(pos2(inner.left(), y), Align2::LEFT_TOP, format!("{:.0} GB used", storage.used_gb), size.clone(), theme::TEXT_MUTED);
    painter.text(pos2(inner.right(), y), Align2::RIGHT_TOP, format!("{:.0} GB free", storage.free_gb), size, theme::TEXT_MUTED);
    let bar = Rect::from_min_size(pos2(inner.left(), y + 21.0), vec2(inner.width(), 6.0));
    painter.rect_filled(bar, 3.0, theme::HOVER);
    let used = Rect::from_min_size(bar.min, vec2(bar.width() * (storage.percent / 100.0).clamp(0.0, 1.0), bar.height()));
    painter.rect_filled(used, 3.0, theme::SUCCESS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_the_hero_and_the_grid() {
        let recent: Vec<i64> = (10..20).collect();
        let go = |from: usize, dir| step(&recent, Some(recent[from]), dir).unwrap() - 10;
        assert_eq!([go(0, Dir::Down), go(0, Dir::Up), go(0, Dir::Left)], [1, 0, 0]);
        assert_eq!([go(1, Dir::Right), go(1, Dir::Left), go(1, Dir::Down), go(1, Dir::Up)], [2, 1, 3, 0]);
        assert_eq!([go(4, Dir::Left), go(4, Dir::Up), go(4, Dir::Right)], [3, 2, 4]);
        assert_eq!(step(&recent, Some(recent[4]), Dir::Down), None);
        assert_eq!(step(&recent, Some(recent[8]), Dir::Down), Some(10), "a game outside the grid starts over");
        assert_eq!(step(&recent[..2], Some(11), Dir::Right), None);
        assert_eq!(step(&[], None, Dir::Down), None);
    }
}
