use super::widgets::{card, circle_button, ease_out_cubic, elided, horizontal_gradient, lerp_color, picture, text_elided};
use super::{fonts, text_run, Cmd, State};
use crate::input::Action;
use crate::model::Model;
use crate::services::media::MediaCommand;
use crate::services::theme;
use crate::ui::icons::Icon;
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const CENTRE: Vec2 = vec2(260.0, 390.0);
const SIDE: Vec2 = vec2(170.0, 255.0);
const PITCH: f32 = 190.0;
/// How much of the last, half-hidden tile shows.
const PEEK: f32 = 130.0;
const SLIDE: f32 = 0.34;
const POP_IN: f32 = 0.4;
const CYCLE: Duration = Duration::from_secs(8);
/// #383B42
const PEEK_SHADE: Color32 = Color32::from_rgb(0x38, 0x3B, 0x42);

/// Where each visible tile is, and where it is sliding to.
#[derive(Default)]
pub struct CarouselView {
    tiles: HashMap<i64, Moving>,
    slots: Vec<i64>,
    /// The game a press landed on, so a click that slides the carousel can't launch a different one.
    clicked: Option<i64>,
}

#[derive(Clone, Copy)]
struct Moving {
    from: f32,
    to: f32,
    since: Instant,
    appeared: Instant,
}

impl Moving {
    fn offset(&self) -> f32 {
        self.from + (self.to - self.from) * ease_out_cubic(self.since.elapsed().as_secs_f32() / SLIDE)
    }
}

impl CarouselView {
    fn update(&mut self, slots: &[i64]) {
        if self.slots == slots {
            return;
        }
        let now = Instant::now();
        let index = |list: &[i64], id: i64| list.iter().position(|&other| other == id).map(|i| i as f32);
        // How far everything moved: the new first tile's old place, or the old first tile's new one.
        let shift = slots
            .first()
            .and_then(|&id| index(&self.slots, id).map(|i| -i))
            .into_iter()
            .chain(self.slots.first().and_then(|&id| index(slots, id)))
            .min_by(|a, b| a.abs().total_cmp(&b.abs()));
        let mut tiles = HashMap::new();
        for (i, &id) in slots.iter().enumerate() {
            let to = i as f32;
            let slides = shift.is_some_and(|shift| index(&self.slots, id).is_some_and(|old| old + shift == to));
            let moving = match self.tiles.get(&id).filter(|_| slides) {
                Some(old) => Moving { from: old.offset(), to, since: now, appeared: old.appeared },
                // New here, or wrapped around to the other end: pop in instead of crossing the row.
                None => Moving { from: to, to, since: now, appeared: now },
            };
            tiles.insert(id, moving);
        }
        self.tiles = tiles;
        self.slots = slots.to_vec();
    }

    fn animating(&self) -> bool {
        self.tiles.values().any(|t| t.since.elapsed().as_secs_f32() < POP_IN || t.appeared.elapsed().as_secs_f32() < POP_IN)
    }
}

/// The tile's place relative to the row's bottom-left corner, for a fractional offset.
fn tile_rect(offset: f32, scale: f32) -> Rect {
    let size = CENTRE + (SIDE - CENTRE) * offset.min(1.0);
    let first = CENTRE.x + PITCH - SIDE.x;
    let left = if offset <= 1.0 { first * offset } else { first + (offset - 1.0) * PITCH };
    Rect::from_min_size(pos2(left, -size.y) * scale, size * scale)
}

pub fn show(state: &mut State, ui: &mut Ui, model: &mut Model, scale: f32, commands: &mut Vec<Cmd>) {
    let area = Rect::from_min_max(ui.max_rect().min + vec2(40.0, 0.0), ui.max_rect().max - vec2(40.0, 84.0));
    let row_top = area.bottom() - CENTRE.y * scale;

    music(state, ui, area, model);
    let carousel = model.library.carousel();
    state.carousel.update(&carousel.slots);
    cycle(state, ui, model);

    // Title block, from the bottom up.
    if let Some(tile) = model.library.selected() {
        let painter = ui.painter().clone();
        let label_y = row_top - 8.0;
        painter.text(pos2(area.left() + 4.0, label_y), Align2::LEFT_BOTTOM, &carousel.label, fonts::semibold(13.0), theme::ICE.gamma_multiply(0.61));
        let play_y = label_y - 17.0 - 44.0 - 28.0;
        let title = elided(&painter, &tile.game.title, fonts::bold(56.0), Color32::WHITE, area.width(), 2);
        let info_y = play_y - 28.0 - 20.0 - 10.0;
        let last = painter.text(pos2(area.left(), info_y), Align2::LEFT_CENTER, tile.last_played_label(), fonts::regular(14.0), theme::ICE);
        painter.text(pos2(last.right() + 20.0, info_y), Align2::LEFT_CENTER, tile.playtime_label(), fonts::regular(14.0), theme::ICE);
        painter.galley(pos2(area.left(), info_y - 10.0 - 14.0 - title.size().y), title, Color32::WHITE);

        let centre = pos2(area.left() + 28.0, play_y);
        if auto_cycles(model) {
            painter.circle_stroke(centre, 26.5, Stroke::new(3.0_f32, Color32::from_white_alpha(0x26)));
            let progress = state.cycle_started.elapsed().as_secs_f32() / CYCLE.as_secs_f32();
            painter.add(arc(centre, 26.5, progress, Stroke::new(3.0_f32, model.theme.accent)));
        }
        if circle_button(ui, &mut state.icons, &model.theme, "play", centre, 44.0, Icon::Play, 1.0).clicked() {
            commands.push(Cmd::LaunchSelected);
        }
        let white = Color32::WHITE;
        text_run(&painter, pos2(area.left() + 70.0, play_y), &[
            ("Press ", fonts::semibold(15.0), white),
            (model.label(Action::Confirm), fonts::bold(15.0), white),
            (" to Play", fonts::semibold(15.0), white),
        ]);
    } else {
        let hint = format!("No games yet. Press {} to add one, or scan for games in Settings.", model.label(Action::Secondary));
        ui.painter().text(area.center(), Align2::CENTER_CENTER, hint, fonts::regular(16.0), theme::TEXT_SECONDARY);
    }

    tiles(state, ui, model, pos2(area.left(), area.bottom()), scale, carousel.has_peek, commands);
    if state.carousel.animating() {
        ui.ctx().request_repaint();
    }
}

fn auto_cycles(model: &Model) -> bool {
    model.settings.home_carousel_auto_cycle_enabled && model.library.home_games().len() > 1
}

/// Moves on to the next game every few seconds, unless something covers the carousel.
fn cycle(state: &mut State, ui: &Ui, model: &mut Model) {
    if !auto_cycles(model) || state.modal.is_some() || state.settings_open || model.running_title.is_some() || model.dialog_open {
        return state.reset_cycle();
    }
    if state.cycle_started.elapsed() >= CYCLE {
        model.library.step_home(1);
        state.reset_cycle();
    }
    ui.ctx().request_repaint_after(Duration::from_millis(33));
}

fn arc(centre: egui::Pos2, radius: f32, progress: f32, stroke: Stroke) -> egui::Shape {
    let steps = (64.0 * progress.clamp(0.0, 1.0)).ceil().max(1.0);
    let point = |i: f32| {
        let angle = std::f32::consts::TAU * progress.clamp(0.0, 1.0) * i / steps;
        centre + vec2(angle.sin(), -angle.cos()) * radius
    };
    egui::Shape::line((0..=steps as usize).map(|i| point(i as f32)).collect(), stroke)
}

fn tiles(state: &mut State, ui: &mut Ui, model: &mut Model, origin: egui::Pos2, scale: f32, has_peek: bool, commands: &mut Vec<Cmd>) {
    let slots = state.carousel.slots.clone();
    let Some(last) = slots.len().checked_sub(1) else { return };
    let full = tile_rect(last as f32, scale);
    let right = origin.x + if has_peek { full.left() + PEEK * scale } else { full.right() };
    // Slightly larger than the tiles, for the focus border and pop-in.
    let clip = Rect::from_min_max(pos2(origin.x, origin.y - CENTRE.y * scale - 2.0), pos2(right, origin.y + 2.0));
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(clip));
    ui.set_clip_rect(clip.intersect(ui.clip_rect()));

    // The centre tile goes last, on top of its neighbours while they slide.
    for &id in slots.iter().rev() {
        let Some(moving) = state.carousel.tiles.get(&id).copied() else { continue };
        let offset = moving.offset();
        let age = moving.appeared.elapsed().as_secs_f32() / POP_IN;
        let place = tile_rect(offset, scale).translate(origin.to_vec2());
        let rect = Rect::from_center_size(place.center(), place.size() * (0.7 + 0.3 * ease_out_cubic(age)));

        let response = ui.interact(place, Id::new(("home tile", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let art = state.artwork(model, id);
        let Some(tile) = model.library.get(id) else { continue };
        let painter = ui.painter().clone();
        let mut painter = painter;
        painter.multiply_opacity(age.clamp(0.0, 1.0));

        painter.rect_filled(rect, 12.0, theme::RAISED);
        let inner = rect.shrink(3.0);
        let font = fonts::semibold((18.0 + (14.0 - 18.0) * offset.min(1.0)) * scale);
        let title = elided(&painter, &tile.game.title, font, theme::TEXT, inner.width() - 12.0, 2);
        let art_rect = Rect::from_min_max(inner.min, pos2(inner.right(), inner.bottom() - title.size().y - 18.0));
        tile_art(&painter, art, art_rect, 9.0, 40.0 * scale, launch_zoom(&ui, id, tile.launching.is_some()));
        painter.galley(pos2(rect.center().x - title.size().x / 2.0, art_rect.bottom() + 6.0), title, theme::TEXT);
        if tile.launching.is_some() {
            launching_cover(&painter, inner, 12.0, 13.0 * scale);
        }
        let border = lerp_color(model.theme.accent, Color32::TRANSPARENT, offset);
        painter.rect_stroke(rect, 12.0, Stroke::new(3.0_f32, border), StrokeKind::Inside);

        if response.double_clicked() && state.carousel.clicked == Some(id) {
            commands.push(Cmd::LaunchSelected);
        } else if response.clicked() {
            state.carousel.clicked = Some(id);
            state.select(model, id);
            state.reset_cycle();
        }
    }
    if has_peek {
        let shade = Rect::from_min_max(pos2(right - 65.0 * scale, origin.y - SIDE.y * scale), pos2(right, origin.y));
        ui.painter().add(horizontal_gradient(shade, Color32::TRANSPARENT, PEEK_SHADE.gamma_multiply(0.9)));
    }
}

/// Eases towards the zoomed-in look while a game launches, and back.
pub fn launch_zoom(ui: &Ui, id: i64, launching: bool) -> f32 {
    let t = ui.ctx().animate_bool_with_time(Id::new(("launch zoom", id)), launching, 0.6);
    1.0 + 0.18 * ease_out_cubic(t)
}

/// A tile's picture, or a gamepad while there is none.
pub fn tile_art(painter: &egui::Painter, art: Option<(egui::TextureId, Vec2)>, rect: Rect, radius: f32, glyph: f32, zoom: f32) {
    match art {
        Some((texture, size)) => picture(painter, texture, size, rect, radius, true, zoom, Color32::WHITE),
        None => {
            painter.rect_filled(rect, radius, theme::HOVER);
            painter.text(rect.center(), Align2::CENTER_CENTER, "🎮", fonts::regular(glyph), theme::TEXT.gamma_multiply(0.4));
        }
    }
}

pub fn launching_cover(painter: &egui::Painter, rect: Rect, radius: f32, size: f32) {
    painter.rect_filled(rect, radius, Color32::from_black_alpha(0xB0));
    painter.text(rect.center(), Align2::CENTER_CENTER, "Launching...", fonts::semibold(size), theme::TEXT);
}

fn music(state: &mut State, ui: &mut Ui, area: Rect, model: &mut Model) {
    match model.now_playing.clone() {
        Some(playing) => {
            let icon = state.playing_icon(ui.ctx(), model);
            let painter = ui.painter().clone();
            let title = elided(&painter, &playing.title, fonts::semibold(13.0), theme::TEXT, 200.0, 2);
            let text_height = title.size().y + 15.0;
            let height = 24.0 + text_height.max(36.0) + 10.0 + 40.0;
            let rect = Rect::from_min_max(area.max - vec2(280.0, height), area.max);
            card(&painter, rect, 10.0);
            let icon_rect = Rect::from_min_size(rect.min + vec2(16.0, 14.0), Vec2::splat(32.0));
            app_icon(&painter, icon, icon_rect, 18.0);
            let text = pos2(rect.left() + 60.0, rect.top() + 12.0 + (36.0 - text_height).max(0.0) / 2.0);
            let below = text + vec2(0.0, title.size().y);
            painter.galley(text, title, theme::TEXT);
            text_elided(&painter, below, Align2::LEFT_TOP, &playing.artist, fonts::regular(11.0), theme::TEXT_SECONDARY, 200.0);

            let middle = pos2(rect.center().x, rect.bottom() - 12.0 - 20.0);
            let play = if playing.playing { Icon::Pause } else { Icon::Play };
            for (id, dx, icon, command) in [
                ("previous", -46.0, Icon::Previous, MediaCommand::Previous),
                ("next", 46.0, Icon::Next, MediaCommand::Next),
            ] {
                let button = Rect::from_center_size(middle + vec2(dx, 0.0), Vec2::splat(36.0));
                let response = ui.interact(button, ui.id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                if response.hovered() {
                    painter.circle_filled(button.center(), 18.0, theme::HOVER);
                }
                state.icons.paint(&painter, icon, Rect::from_center_size(button.center(), Vec2::splat(13.0)), theme::TEXT);
                if response.clicked() {
                    model.media.send(command);
                }
            }
            if circle_button(ui, &mut state.icons, &model.theme, "play pause", middle, 40.0, play, 1.0).clicked() {
                model.media.send(MediaCommand::TogglePlayPause);
            }
        }
        None => {
            const BUTTON: f32 = 52.0;
            const GAP: f32 = 8.0;
            let painter = ui.painter().clone();
            let apps = model.settings.music_apps.clone();
            state.selected_music = state.selected_music.min(apps.len().saturating_sub(1));
            let width = (apps.len() + 1) as f32 * (BUTTON + GAP) - GAP;
            let hint_height = if apps.is_empty() { 0.0 } else { 22.0 };
            let left = area.right() - width;
            let top = area.bottom() - hint_height - BUTTON;
            let mut launch = None;
            for i in 0..=apps.len() {
                let rect = Rect::from_min_size(pos2(left + i as f32 * (BUTTON + GAP), top), Vec2::splat(BUTTON));
                let response = ui.interact(rect, ui.id().with(("music app", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                let fill = if response.hovered() { theme::HOVER } else { theme::RAISED };
                let marked = i < apps.len() && i == state.selected_music;
                let border = if marked { model.theme.accent } else { theme::BORDER };
                let width = if marked && state.music_focused { 3.0_f32 } else { 1.0 };
                painter.rect(rect, 10.0, fill, Stroke::new(width, border), StrokeKind::Inside);
                match apps.get(i) {
                    Some(app) => {
                        let icon = state.app_icon(ui.ctx(), &app.executable_path);
                        app_icon(&painter, icon, Rect::from_center_size(rect.center(), Vec2::splat(34.0)), 16.0);
                        if response.on_hover_text(&app.name).clicked() {
                            launch = Some(i);
                        }
                    }
                    None => {
                        painter.text(rect.center(), Align2::CENTER_CENTER, "+", fonts::bold(20.0), theme::TEXT);
                        if response.on_hover_text("Add a music app").clicked() {
                            model.add_music_app_with_dialog();
                        }
                    }
                }
            }
            if let Some(index) = launch {
                state.selected_music = index;
                model.launch_music_app(index);
            }
            if !apps.is_empty() {
                let hint = format!("▲▼ Select   {} Launch", model.label(Action::Confirm));
                painter.text(pos2(left + width / 2.0, area.bottom()), Align2::CENTER_BOTTOM, hint, fonts::regular(10.0), theme::TEXT_SECONDARY);
            }
        }
    }
}

fn app_icon(painter: &egui::Painter, icon: Option<egui::TextureId>, rect: Rect, glyph: f32) {
    match icon {
        Some(icon) => {
            painter.image(icon, rect, super::widgets::UNIT, Color32::WHITE);
        }
        None => {
            painter.text(rect.center(), Align2::CENTER_CENTER, "🎵", fonts::regular(glyph), theme::TEXT_SECONDARY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_line_up_without_overlapping() {
        let hero = tile_rect(0.0, 1.0);
        assert_eq!((hero.left(), hero.right(), hero.bottom()), (0.0, 260.0, 0.0));
        for i in 0..8 {
            let gap = tile_rect(i as f32 + 1.0, 1.0).left() - tile_rect(i as f32, 1.0).right();
            assert!((gap - 20.0).abs() < 0.01, "{gap}");
        }
        assert_eq!(tile_rect(2.0, 0.5).size(), SIDE * 0.5);
    }

    #[test]
    fn neighbours_slide_and_wrapped_tiles_pop_in() {
        let mut view = CarouselView::default();
        view.update(&[1, 2, 3]);
        view.update(&[2, 3, 1]);
        let from = |view: &CarouselView, id| view.tiles[&id].from.round();
        assert_eq!((from(&view, 2), from(&view, 3), from(&view, 1)), (1.0, 2.0, 2.0));
        let mut view = CarouselView::default();
        view.update(&[1, 2, 3]);
        view.update(&[3, 1, 2]);
        assert_eq!((from(&view, 1), from(&view, 2), from(&view, 3)), (0.0, 1.0, 0.0));
    }
}
