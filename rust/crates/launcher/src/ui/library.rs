use super::home::{launch_zoom, launching_cover, tile_art};
use super::modals::Modal;
use super::widgets::elided;
use super::{fonts, particles, Cmd, State};
use crate::model::Model;
use crate::services::theme;
use egui::{pos2, vec2, Align2, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

const TILE: Vec2 = vec2(220.0, 300.0);
const GAP: f32 = 24.0;

pub fn show(state: &mut State, ui: &mut Ui, model: &mut Model, scale: f32, commands: &mut Vec<Cmd>) {
    particles::show(ui.painter(), ui.max_rect(), ui.input(|i| i.time));
    let area = Rect::from_min_max(ui.max_rect().min + vec2(24.0, 0.0), ui.max_rect().max - vec2(24.0, 76.0));
    let ids = model.library.visible();
    if ids.is_empty() {
        let text = if model.library.games.is_empty() {
            "Your library is empty. Add a game, or scan for games in Settings."
        } else {
            "No games match your search."
        };
        ui.painter().text(area.center(), Align2::CENTER_CENTER, text, fonts::regular(16.0), theme::TEXT_MUTED);
        state.selected_rect = None;
        return;
    }

    let tile = TILE * scale;
    let cell = tile + Vec2::splat(GAP);
    let columns = ((area.width() / cell.x) as usize).max(1);
    state.library_columns = columns;
    let rows = ids.len().div_ceil(columns);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
    egui::ScrollArea::vertical().id_salt("library").auto_shrink(false).show_viewport(&mut ui, |ui, viewport| {
        ui.set_height(rows as f32 * cell.y);
        let origin = ui.max_rect().min;
        let rect_of = |i: usize| {
            let corner = origin + vec2((i % columns) as f32 * cell.x, (i / columns) as f32 * cell.y);
            Rect::from_min_size(corner + Vec2::splat(GAP / 2.0), tile)
        };
        if let Some(i) = ids.iter().position(|&id| Some(id) == model.library.selected) {
            state.selected_rect = Some(rect_of(i));
            if std::mem::take(&mut state.scroll_to_selection) {
                ui.scroll_to_rect(rect_of(i).expand(GAP), None);
            }
        }

        let first = (viewport.top() / cell.y).floor().max(0.0) as usize * columns;
        let end = ((viewport.bottom() / cell.y).ceil().max(0.0) as usize * columns).min(ids.len());
        // The selected tile grows over its neighbours, so it is drawn last.
        let mut order: Vec<usize> = (first.min(end)..end).collect();
        order.sort_by_key(|&i| Some(ids[i]) == model.library.selected);
        for i in order {
            let id = ids[i];
            let place = rect_of(i);
            let response = ui.interact(place, Id::new(("library tile", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            draw(state, ui, model, id, place, scale, response.hovered());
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
}

fn draw(state: &mut State, ui: &Ui, model: &Model, id: i64, place: Rect, scale: f32, hovered: bool) {
    let selected = model.library.selected == Some(id);
    let t = ui.ctx().animate_bool_with_time_and_easing(Id::new(("grow", id)), selected, 0.15, egui::emath::easing::cubic_out);
    let grow = 1.0 + 0.08 * t;
    let rect = Rect::from_center_size(place.center(), place.size() * grow);
    let art = state.artwork(model, id);
    let Some(tile) = model.library.get(id) else { return };
    let painter = ui.painter();

    painter.rect_filled(rect, 10.0 * grow, if hovered { theme::HOVER } else { theme::RAISED });
    painter.rect_filled(rect, 10.0 * grow, model.theme.accent.gamma_multiply(0.08 * t));
    let title = elided(painter, &tile.game.title, fonts::semibold(15.0 * scale * grow), theme::TEXT, rect.width() - 24.0, 2);
    let art_rect = Rect::from_min_max(rect.min + Vec2::splat(10.0 * grow), pos2(rect.right() - 10.0 * grow, rect.bottom() - title.size().y - 24.0));
    tile_art(painter, art, art_rect, 6.0, 48.0 * scale, launch_zoom(ui, id, tile.launching.is_some()));
    painter.galley(pos2(rect.center().x - title.size().x / 2.0, art_rect.bottom() + 10.0), title, theme::TEXT);
    if tile.launching.is_some() {
        launching_cover(painter, rect, 10.0, 14.0 * scale);
    }
    painter.rect_stroke(rect, 10.0 * grow, Stroke::new(3.0_f32, model.theme.mid.gamma_multiply(t)), StrokeKind::Inside);
}
