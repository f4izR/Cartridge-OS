//! The last game played, the ones before it, and how the PC is doing.

use super::home::{launch_zoom, launching_cover, tile_art};
use super::nav::Dir;
use super::widgets::{accent_ring, elided, horizontal_gradient, picture, text_elided};
use super::{fade_out, fonts, page_heading, Cmd, Layout, State};
use crate::input::Action;
use crate::model::Model;
use crate::services::theme;
use crate::ui::icons::Icon;
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Id, Painter, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

const HERO_HEIGHT: f32 = 372.0;
const ROW_HEIGHT: f32 = 188.0;
const GAP: f32 = 20.0;
const PADDING: f32 = 24.0;
const RADIUS: f32 = 18.0;
/// The selected card's ring and glow stick out this far.
const BLEED: f32 = 24.0;
/// The big card plus a row of four.
const SHOWN: usize = 5;

/// Where a direction leads: the big card on top, then the others under it, `columns` to a row.
pub fn step(recent: &[i64], selected: Option<i64>, columns: usize, dir: Dir) -> Option<i64> {
    let shown = recent.len().min(SHOWN);
    let at = selected.and_then(|id| recent[..shown].iter().position(|&r| r == id));
    let next = match (at, dir) {
        (None, _) => 0,
        (Some(0), Dir::Down) => 1,
        (Some(0), _) => 0,
        (Some(i), Dir::Up) => i.saturating_sub(columns),
        (Some(i), Dir::Down) => i + columns,
        (Some(i), Dir::Left) => if (i - 1) % columns == 0 { i } else { i - 1 },
        (Some(i), Dir::Right) => if i % columns == 0 { i } else { i + 1 },
    };
    // Nothing there (a short list): stay.
    recent[..shown].get(next).copied()
}

pub fn show(state: &mut State, ui: &mut Ui, model: &mut Model, layout: Layout, commands: &mut Vec<Cmd>) {
    page_heading(ui, layout, "Recently Played", "");
    let body = layout.body();
    let recent: Vec<i64> = model.library.recent.iter().take(SHOWN).copied().collect();
    let Some((&hero, others)) = recent.split_first() else {
        ui.painter().text(body.center(), Align2::CENTER_BOTTOM, "Nothing played yet", fonts::semibold(26.0 * layout.text), theme::TEXT);
        let hint = "Games show up here once you have played them.";
        ui.painter().text(body.center() + vec2(0.0, 12.0), Align2::CENTER_TOP, hint, fonts::regular(17.0 * layout.text), theme::TEXT_SOFT);
        return;
    };

    let k = layout.text;
    let gap = GAP * k;
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body.expand2(vec2(BLEED, 0.0))));
    egui::ScrollArea::vertical().id_salt("recent").auto_shrink(false).show(&mut ui, |ui| {
        // Four in a row, or two by two where that gets too tight.
        let columns = if body.width() >= 1200.0 { 4 } else { 2 };
        state.recent_columns = columns;
        let cell = vec2((body.width() - gap * (columns - 1) as f32) / columns as f32, ROW_HEIGHT * k);
        let rows = others.len().div_ceil(columns);
        let height = HERO_HEIGHT * k + rows as f32 * (cell.y + gap) + 2.0 * BLEED;
        let (all, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let origin = all.min + Vec2::splat(BLEED);

        let overview = Rect::from_min_size(pos2(origin.x + body.width() - 380.0 * k, origin.y), vec2(380.0, HERO_HEIGHT) * k);
        system_overview(ui.painter(), model, overview, k);
        let hero_rect = Rect::from_min_max(origin, pos2(overview.left() - gap, overview.bottom()));
        hero_card(state, ui, model, hero, hero_rect, k, commands);

        for (i, &id) in others.iter().enumerate() {
            let place = vec2((i % columns) as f32 * (cell.x + gap), (i / columns) as f32 * (cell.y + gap));
            let corner = pos2(origin.x, hero_rect.bottom() + gap) + place;
            row(state, ui, model, id, Rect::from_min_size(corner, cell), k, commands);
        }
    });
    fade_out(&ui, layout);
}

/// The see-through card every game sits on, with a ring while it is selected. Also scrolls to it after a
/// key press.
fn game_card(state: &mut State, ui: &mut Ui, model: &mut Model, id: i64, rect: Rect, k: f32, commands: &mut Vec<Cmd>) {
    let selected = model.library.selected == Some(id);
    let t = ui.ctx().animate_bool_with_time_and_easing(Id::new(("recent ring", id)), selected, 0.15, egui::emath::easing::cubic_out);
    if selected && std::mem::take(&mut state.scroll_to_selection) {
        ui.scroll_to_rect(rect.expand(BLEED), None);
    }
    let response = ui.interact(rect, Id::new(("recent", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if response.double_clicked() {
        commands.push(Cmd::LaunchSelected);
    } else if response.clicked() {
        state.select(model, id);
    }
    accent_ring(ui.painter(), rect, RADIUS * k, model.theme.accent, t);
    // Keeps the ring's glow from shining through.
    ui.painter().rect_filled(rect, RADIUS * k, theme::BACKGROUND);
    panel(ui.painter(), rect, k);
    if response.hovered() && !selected {
        ui.painter().rect_filled(rect, RADIUS * k, Color32::from_white_alpha(10));
    }
}

fn panel(painter: &Painter, rect: Rect, k: f32) {
    painter.rect(rect, RADIUS * k, theme::CARD, Stroke::new(1.0_f32, theme::HAIRLINE), StrokeKind::Inside);
}

fn hero_card(state: &mut State, ui: &mut Ui, model: &mut Model, id: i64, rect: Rect, k: f32, commands: &mut Vec<Cmd>) {
    game_card(state, ui, model, id, rect, k, commands);
    let art = state.artwork(model, id);
    let accent = model.theme.accent;
    let Some(tile) = model.library.get(id) else { return };
    let painter = ui.painter().clone();
    if let Some((texture, size)) = art {
        // The cover again, large and faint, fades in towards the right.
        let wide = rect.shrink(1.0).split_left_right_at_fraction(0.4).1;
        picture(&painter, texture, size, wide, RADIUS * k - 1.0, true, 1.0, Color32::from_white_alpha(0x70));
        let solid = theme::mix(theme::BACKGROUND, theme::RAISED, 0.8);
        painter.add(horizontal_gradient(wide.expand2(vec2(1.0, 0.0)), solid, Color32::TRANSPARENT));
    }
    let height = rect.height() - 2.0 * PADDING * k;
    let art_rect = Rect::from_min_size(rect.min + Vec2::splat(PADDING * k), vec2(height / 1.5, height));
    let radius = 10.0 * k;
    tile_art(&painter, art, "", art_rect, radius, 18.0 * k, launch_zoom(ui, id, tile.launching.is_some()));
    if tile.launching.is_some() {
        launching_cover(&painter, art_rect, radius, 18.0 * k);
    }

    let left = art_rect.right() + 36.0 * k;
    let width = rect.right() - 36.0 * k - left;
    let title = elided(&painter, &tile.game.title, fonts::bold(42.0 * k), Color32::WHITE, width, 2);
    painter.galley(pos2(left - 2.0, art_rect.top() + 6.0 * k), title, Color32::WHITE);

    // The button lines up with the bottom of the cover, the times sit on top of it.
    let button = Rect::from_min_size(pos2(left, art_rect.bottom() - 52.0 * k), vec2(168.0, 52.0) * k);
    let mut x = left;
    let source = tile.source_label().unwrap_or("This PC").to_owned();
    for (label, value) in [("Time played", tile.playtime_label()), ("Last played", tile.last_played_label()), ("From", source)] {
        let label = painter.text(pos2(x, button.top() - 84.0 * k), Align2::LEFT_CENTER, label, fonts::regular(15.0 * k), theme::TEXT_SOFT);
        let value = painter.text(pos2(x, button.top() - 54.0 * k), Align2::LEFT_CENTER, value, fonts::semibold(22.0 * k), theme::TEXT);
        x = label.right().max(value.right()) + 44.0 * k;
    }
    let response = ui.interact(button, ui.id().with("continue"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let fill = if response.hovered() { model.theme.accent_hover } else { accent };
    painter.rect_filled(button.shrink(if response.is_pointer_button_down_on() { 1.5 } else { 0.0 }), button.height() / 2.0, fill);
    let icon = Rect::from_center_size(button.left_center() + vec2(42.0 * k, 0.0), vec2(14.0, 16.0) * k);
    state.icons.paint(&painter, Icon::Play, icon, theme::ON_ACCENT);
    painter.text(icon.right_center() + vec2(12.0 * k, 0.0), Align2::LEFT_CENTER, "Continue", fonts::semibold(17.0 * k), theme::ON_ACCENT);
    if response.on_hover_text(format!("Play ({})", model.label(Action::Confirm))).clicked() {
        model.library.select(id);
        commands.push(Cmd::LaunchSelected);
    }
}

fn row(state: &mut State, ui: &mut Ui, model: &mut Model, id: i64, rect: Rect, k: f32, commands: &mut Vec<Cmd>) {
    game_card(state, ui, model, id, rect, k, commands);
    let art = state.artwork(model, id);
    let Some(tile) = model.library.get(id) else { return };
    let painter = ui.painter();
    let padding = 14.0 * k;
    let height = rect.height() - 2.0 * padding;
    let art_rect = Rect::from_min_size(rect.min + Vec2::splat(padding), vec2(height / 1.5, height));
    tile_art(painter, art, "", art_rect, 6.0 * k, 14.0 * k, launch_zoom(ui, id, tile.launching.is_some()));
    if tile.launching.is_some() {
        launching_cover(painter, art_rect, 6.0 * k, 14.0 * k);
    }
    let left = art_rect.right() + 20.0 * k;
    let width = rect.right() - padding - left;
    let title = elided(painter, &tile.game.title, fonts::semibold(20.0 * k), theme::TEXT, width, 2);
    painter.galley(pos2(left, art_rect.top() + 6.0 * k), title, theme::TEXT);
    let bottom = art_rect.bottom() - 6.0 * k;
    text_elided(painter, pos2(left, bottom), Align2::LEFT_BOTTOM, &tile.last_played_label(), fonts::regular(15.0 * k), theme::TEXT_SOFT, width);
    text_elided(painter, pos2(left, bottom - 24.0 * k), Align2::LEFT_BOTTOM, &tile.playtime_label(), fonts::semibold(17.0 * k), theme::TEXT, width);
}

fn system_overview(painter: &Painter, model: &Model, rect: Rect, k: f32) {
    panel(painter, rect, k);
    let inner = rect.shrink(28.0 * k);
    painter.text(inner.min, Align2::LEFT_TOP, "This PC", fonts::semibold(20.0 * k), theme::TEXT);
    let storage = &model.storage;
    let drive = format!("Drive {} used", model.storage_drive().trim_end_matches('\\'));
    let lines = [
        ("Games installed".to_owned(), model.library.games.len().to_string()),
        ("Launcher open for".to_owned(), model.uptime_label()),
        (drive, format!("{:.0}%", storage.percent)),
    ];
    let mut y = inner.top() + 72.0 * k;
    for (label, value) in lines {
        painter.text(pos2(inner.left(), y), Align2::LEFT_CENTER, label, fonts::regular(16.0 * k), theme::TEXT_SOFT);
        painter.text(pos2(inner.right(), y), Align2::RIGHT_CENTER, value, fonts::semibold(20.0 * k), theme::TEXT);
        y += 48.0 * k;
    }
    let bar = Rect::from_min_size(pos2(inner.left(), y - 14.0 * k), vec2(inner.width(), 8.0 * k));
    painter.rect_filled(bar, bar.height() / 2.0, theme::PILL);
    let color = if storage.percent >= 90.0 { theme::ERROR } else { model.theme.accent };
    let used = Rect::from_min_size(bar.min, vec2(bar.width() * (storage.percent / 100.0).clamp(0.0, 1.0), bar.height()));
    painter.rect_filled(used, bar.height() / 2.0, color);
    let y = bar.bottom() + 14.0 * k;
    painter.text(pos2(inner.left(), y), Align2::LEFT_TOP, format!("{:.0} GB used", storage.used_gb), fonts::regular(14.0 * k), theme::TEXT_SOFT);
    painter.text(pos2(inner.right(), y), Align2::RIGHT_TOP, format!("{:.0} GB free", storage.free_gb), fonts::regular(14.0 * k), theme::TEXT_SOFT);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walks_the_big_card_and_the_row() {
        let recent: Vec<i64> = (10..20).collect();
        let go = |from: usize, dir| step(&recent, Some(recent[from]), 4, dir).unwrap_or(-1) - 10;
        assert_eq!([go(0, Dir::Down), go(0, Dir::Up), go(0, Dir::Left)], [1, 0, 0]);
        assert_eq!([go(1, Dir::Right), go(1, Dir::Left), go(4, Dir::Right), go(1, Dir::Up)], [2, 1, 4, 0]);
        assert_eq!([go(4, Dir::Left), go(4, Dir::Up)], [3, 0]);
        assert_eq!(step(&recent, Some(recent[4]), 4, Dir::Down), None);
        let two = |from: usize, dir| step(&recent, Some(recent[from]), 2, dir).unwrap_or(-1) - 10;
        assert_eq!([two(1, Dir::Down), two(4, Dir::Up), two(2, Dir::Up), two(2, Dir::Right)], [3, 2, 0, 2]);
        assert_eq!(step(&recent, Some(recent[8]), 4, Dir::Down), Some(10), "a game outside the row starts over");
        assert_eq!(step(&recent[..2], Some(11), 4, Dir::Right), None);
        assert_eq!(step(&[], None, 4, Dir::Down), None);
    }
}
