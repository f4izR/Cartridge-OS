//! Every game as a wall of covers.

use super::home::{launch_zoom, launching_cover, tile_art};
use super::modals::Modal;
use super::widgets::{accent_ring, text_elided};
use super::{fade_out, fonts, header, page_heading, Cmd, Layout, State};
use crate::input::Action;
use crate::model::Model;
use crate::services::theme;
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Id, Rect, Sense, Ui, Vec2};

/// Covers get at least this wide, then grow until the row is full.
const COVER: f32 = 216.0;
const GAP: f32 = 24.0;
/// Room for the name under a cover.
const NAME: f32 = 52.0;
const RADIUS: f32 = 12.0;
/// The selected cover's ring and glow stick out of the grid this far.
const BLEED: f32 = 24.0;

pub fn show(state: &mut State, ui: &mut Ui, model: &mut Model, layout: Layout, commands: &mut Vec<Cmd>) {
    let ids = model.library.visible();
    let filtered = !model.library.search.is_empty();
    let note = match (ids.len(), filtered) {
        (1, false) => "1 game".into(),
        (count, false) => format!("{count} games"),
        (count, true) => format!("{count} of {}", model.library.games.len()),
    };
    page_heading(ui, layout, "Library", &note);
    let body = layout.body();
    header::search_box(state, ui, pos2(body.right(), layout.heading_y()), layout.text, model);
    if ids.is_empty() {
        let (text, hint) = if model.library.games.is_empty() {
            ("Your library is empty", format!("Press {} to add a game, or scan for games in Settings.", model.label(Action::Secondary)))
        } else {
            ("No games match your search", format!("Press {} to see all games again.", model.label(Action::Back)))
        };
        ui.painter().text(body.center(), Align2::CENTER_BOTTOM, text, fonts::semibold(26.0 * layout.text), theme::TEXT);
        ui.painter().text(body.center() + vec2(0.0, 12.0), Align2::CENTER_TOP, hint, fonts::regular(17.0 * layout.text), theme::TEXT_SOFT);
        state.selected_rect = None;
        return;
    }

    // A search can hide the selected game. Confirm must start one that is on screen.
    if filtered && !model.library.selected.is_some_and(|id| ids.contains(&id)) {
        model.library.select(ids[0]);
    }

    let gap = GAP * layout.scale;
    let columns = (((body.width() + gap) / (COVER * layout.scale + gap)) as usize).max(1);
    let width = (body.width() - gap * (columns - 1) as f32) / columns as f32;
    let cover = vec2(width, width * 1.5);
    let cell = cover + vec2(gap, NAME * layout.text + gap * 0.5);
    state.library_columns = columns;
    let rows = ids.len().div_ceil(columns);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body.expand2(vec2(BLEED, 0.0))));
    egui::ScrollArea::vertical().id_salt("library").auto_shrink(false).show_viewport(&mut ui, |ui, viewport| {
        ui.set_height(rows as f32 * cell.y + BLEED);
        let origin = ui.max_rect().min + Vec2::splat(BLEED);
        let rect_of = |i: usize| Rect::from_min_size(origin + vec2((i % columns) as f32 * cell.x, (i / columns) as f32 * cell.y), cover);
        if let Some(i) = ids.iter().position(|&id| Some(id) == model.library.selected) {
            state.selected_rect = Some(rect_of(i));
            if std::mem::take(&mut state.scroll_to_selection) {
                let mut whole = rect_of(i).expand(BLEED);
                whole.max.y += NAME * layout.text;
                ui.scroll_to_rect(whole, None);
            }
        }

        let first = ((viewport.top() - BLEED) / cell.y).floor().max(0.0) as usize * columns;
        let end = ((viewport.bottom() / cell.y).ceil().max(0.0) as usize * columns).min(ids.len());
        // The selected cover grows over its neighbours, so it is drawn last.
        let mut order: Vec<usize> = (first.min(end)..end).collect();
        order.sort_by_key(|&i| Some(ids[i]) == model.library.selected);
        for i in order {
            let id = ids[i];
            let place = rect_of(i);
            let whole = Rect::from_min_max(place.min, place.max + vec2(0.0, NAME * layout.text));
            let response = ui.interact(whole, Id::new(("library tile", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            draw(state, ui, model, id, place, layout, response.hovered());
            if response.double_clicked() {
                commands.push(Cmd::LaunchSelected);
            } else if response.clicked() {
                state.select(model, id);
            } else if response.secondary_clicked() {
                model.library.select(id);
                state.modal = Some(Modal::GameMenu { id, at: response.interact_pointer_pos() });
            }
        }
    });
    fade_out(&ui, layout);
}

fn draw(state: &mut State, ui: &Ui, model: &Model, id: i64, place: Rect, layout: Layout, hovered: bool) {
    let selected = model.library.selected == Some(id);
    let t = ui.ctx().animate_bool_with_time_and_easing(Id::new(("grow", id)), selected, 0.15, egui::emath::easing::cubic_out);
    let rect = Rect::from_center_size(place.center(), place.size() * (1.0 + 0.03 * t));
    let radius = RADIUS * layout.scale.max(0.7);
    let art = state.artwork(model, id);
    let Some(tile) = model.library.get(id) else { return };
    let painter = ui.painter();
    accent_ring(painter, rect, radius, model.theme.accent, t);
    tile_art(painter, art, &tile.game.title, rect, radius, 17.0 * layout.text, launch_zoom(ui, id, tile.launching.is_some()));
    if tile.launching.is_some() {
        launching_cover(painter, rect, radius, 17.0 * layout.text);
    } else if hovered && !selected {
        painter.rect_filled(rect, radius, Color32::from_white_alpha(14));
    }
    let color = if selected || hovered { theme::TEXT } else { theme::TEXT_SECONDARY };
    let at = pos2(place.left() + 2.0, place.bottom() + 28.0 * layout.text);
    text_elided(painter, at, Align2::LEFT_CENTER, &tile.game.title, fonts::semibold(16.0 * layout.text), color, place.width() - 4.0);
}
