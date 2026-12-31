//! The game carousel: the selected game's name over its tile, what was played under it, and what is
//! playing on the PC at the right.

use super::music::{self, MusicPanel};
use super::widgets::{accent_ring, ease_out_cubic, elided, picture, text_elided};
use super::{fonts, Cmd, Layout, Screen, State};
use crate::input::Action;
use crate::model::{Carousel, Model};
use crate::services::media::{is_spotify, MediaCommand};
use crate::services::theme;
use crate::ui::icons::Icon;
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Sides of the selected game's square tile and of the ones after it.
const BIG: f32 = 328.0;
const SMALL: f32 = 220.0;
const GAP: f32 = 20.0;
const RADIUS: f32 = 14.0;
/// Room under the tiles for the played time and the hints.
const BELOW: f32 = 134.0;
const SLIDE: f32 = 0.34;
const POP_IN: f32 = 0.4;
/// How long the name and the times take to appear for a newly selected game.
const REVEAL: f32 = 0.3;
const CYCLE: Duration = Duration::from_secs(8);

/// Where each visible tile is, and where it is sliding to.
#[derive(Default)]
pub struct CarouselView {
    tiles: HashMap<i64, Moving>,
    slots: Vec<i64>,
    /// The game a press landed on, so a click that slides the carousel can't launch a different one.
    clicked: Option<i64>,
    /// When the selected game last changed.
    revealed: Option<Instant>,
    /// The mouse rests on the row, so it shouldn't move by itself.
    hovered: bool,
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
        if self.slots.first() != slots.first() {
            self.revealed = Some(now);
        }
        self.tiles = tiles;
        self.slots = slots.to_vec();
    }

    fn animating(&self) -> bool {
        self.tiles.values().any(|t| t.since.elapsed().as_secs_f32() < POP_IN || t.appeared.elapsed().as_secs_f32() < POP_IN)
            || self.revealed.is_some_and(|at| at.elapsed().as_secs_f32() < 2.0 * REVEAL)
    }

    /// How far the text for the selected game has faded in. Later parts follow a moment after the first.
    fn reveal(&self, part: u8) -> f32 {
        let since = self.revealed.map_or(1.0, |at| at.elapsed().as_secs_f32());
        ease_out_cubic((since - 0.07 * part as f32) / REVEAL)
    }
}

/// The tile's place relative to the row's bottom-left corner, for a fractional offset.
fn tile_rect(offset: f32, scale: f32) -> Rect {
    let size = BIG + (SMALL - BIG) * offset.min(1.0);
    let left = if offset <= 1.0 { (BIG + GAP) * offset } else { BIG + GAP + (offset - 1.0) * (SMALL + GAP) };
    Rect::from_min_size(pos2(left, -size) * scale, Vec2::splat(size) * scale)
}

pub fn show(state: &mut State, ui: &mut Ui, model: &mut Model, layout: Layout, commands: &mut Vec<Cmd>) {
    let (scale, text) = (layout.scale, layout.text);
    let row = layout.columns(0.0, layout.screen.bottom() - BELOW * text);
    let origin = pos2(row.left(), row.bottom());

    let side = Rect::from_min_max(pos2(row.right() - 400.0 * text, 0.0), pos2(row.right(), origin.y - SMALL * scale - 24.0 * scale));
    music(state, ui, side, text, model);
    let carousel = model.library.carousel();
    state.carousel.update(&carousel.slots);
    cycle(state, ui, model);

    let Some(tile) = model.library.selected() else {
        let at = layout.screen.center();
        ui.painter().text(at, Align2::CENTER_BOTTOM, "No games yet", fonts::semibold(34.0 * text), theme::TEXT);
        let hint = format!("Press {} to add one, or scan for games in Settings.", model.label(Action::Secondary));
        ui.painter().text(at + vec2(0.0, 14.0), Align2::CENTER_TOP, hint, fonts::regular(18.0 * text), theme::TEXT_SOFT);
        return;
    };

    // The name sits on the selected tile, as wide as the row lets it be.
    let mut painter = ui.painter().clone();
    let shown = state.carousel.reveal(0);
    painter.multiply_opacity(shown);
    let title = elided(&painter, &tile.game.title, fonts::bold(46.0 * text), Color32::WHITE, side.left() - row.left() - 48.0 * scale, 1);
    let top = origin.y - BIG * scale - 18.0 * scale - title.size().y;
    painter.galley(pos2(row.left() - 2.0, top + 10.0 * (1.0 - shown)), title, Color32::WHITE);

    let mut left = row.left();
    for (i, (label, value)) in [("Time played", tile.playtime_label()), ("Last played", tile.last_played_label())].into_iter().enumerate() {
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(state.carousel.reveal(1 + i as u8));
        let label = painter.text(pos2(left, layout.hints_y() - 32.0 * text), Align2::LEFT_CENTER, label, fonts::regular(16.0 * text), theme::TEXT_SOFT);
        let value = painter.text(pos2(left, layout.hints_y()), Align2::LEFT_CENTER, value, fonts::semibold(24.0 * text), theme::TEXT);
        left = label.right().max(value.right()) + 48.0 * text;
    }

    tiles(state, ui, model, origin, scale, &carousel, commands);
    if state.carousel.animating() {
        ui.ctx().request_repaint();
    }
}

fn auto_cycles(model: &Model) -> bool {
    model.settings.home_carousel_auto_cycle_enabled && model.library.home_games().len() > 1
}

/// Moves on to the next game every few seconds, unless something covers the carousel or the mouse is on it.
fn cycle(state: &mut State, ui: &Ui, model: &mut Model) {
    let busy = state.modal.is_some() || state.carousel.hovered || model.running_title.is_some() || model.dialog_open;
    if !auto_cycles(model) || busy {
        return state.reset_cycle();
    }
    if state.cycle_started.elapsed() >= CYCLE {
        model.library.step_home(1);
        state.reset_cycle();
    }
    ui.ctx().request_repaint_after(Duration::from_millis(33));
}

fn tiles(state: &mut State, ui: &mut Ui, model: &mut Model, origin: Pos2, scale: f32, carousel: &Carousel, commands: &mut Vec<Cmd>) {
    let slots = &carousel.slots;
    let radius = RADIUS * scale;
    let mut hovered = false;
    // The selected tile goes last, on top of its neighbours while they slide.
    for &id in slots.iter().rev() {
        let Some(moving) = state.carousel.tiles.get(&id).copied() else { continue };
        let offset = moving.offset();
        let age = moving.appeared.elapsed().as_secs_f32() / POP_IN;
        let place = tile_rect(offset, scale).translate(origin.to_vec2());
        let response = ui.interact(place, Id::new(("home tile", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hovered |= response.hovered();
        let pressed = ui.ctx().animate_bool_with_time(response.id.with("press"), response.is_pointer_button_down_on(), 0.1);
        let rect = Rect::from_center_size(place.center(), place.size() * (0.85 + 0.15 * ease_out_cubic(age)) * (1.0 - 0.03 * pressed));

        let art = state.artwork(model, id);
        let Some(tile) = model.library.get(id) else { continue };
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(age.clamp(0.0, 1.0));

        let selected = 1.0 - offset.clamp(0.0, 1.0);
        accent_ring(&painter, rect, radius, model.theme.accent, selected);
        tile_art(&painter, art, &tile.game.title, rect, radius, 18.0 * scale.max(0.7), launch_zoom(ui, id, tile.launching.is_some()));
        if response.hovered() && selected < 0.5 {
            painter.rect_filled(rect, radius, Color32::from_white_alpha(14));
        }
        if tile.launching.is_some() {
            launching_cover(&painter, rect, radius, 18.0 * scale.max(0.7));
        } else if selected == 1.0 && auto_cycles(model) && !state.carousel.hovered && model.running_title.is_none() {
            // Fills up until the next game's turn.
            let line = Rect::from_min_max(pos2(rect.left() + radius, rect.bottom() - 12.0 * scale), pos2(rect.right() - radius, rect.bottom() - 8.0 * scale));
            let progress = (state.cycle_started.elapsed().as_secs_f32() / CYCLE.as_secs_f32()).min(1.0);
            painter.rect_filled(line, 2.0, Color32::from_black_alpha(0x70));
            painter.rect_filled(Rect::from_min_size(line.min, vec2(line.width() * progress, line.height())), 2.0, Color32::WHITE);
        }

        // One click brings a game to the front, another starts it.
        if response.double_clicked() {
            if state.carousel.clicked == model.library.selected {
                commands.push(Cmd::LaunchSelected);
            }
        } else if response.clicked() {
            state.carousel.clicked = Some(id);
            if model.library.selected == Some(id) {
                commands.push(Cmd::LaunchSelected);
            }
            state.select(model, id);
            state.reset_cycle();
        }
    }
    if !carousel.stack.is_empty() {
        let place = tile_rect(slots.len() as f32, scale).translate(origin.to_vec2());
        stack(state, ui, model, place, radius, carousel);
    }
    state.carousel.hovered = hovered;
}

/// The games that didn't fit in the row, as a folder that leads to the Library.
fn stack(state: &mut State, ui: &mut Ui, model: &mut Model, rect: Rect, radius: f32, carousel: &Carousel) {
    let response = ui.interact(rect, Id::new("home stack"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui.painter().clone();
    painter.rect_filled(rect, radius, theme::GLASS);
    painter.rect_filled(rect, radius, if response.hovered() { theme::PILL } else { theme::HAIRLINE });
    let padding = rect.width() * 0.08;
    let cell = (rect.width() - 3.0 * padding) / 2.0;
    let inner = (radius - padding).max(6.0 * rect.width() / SMALL);
    // The last place counts the rest, unless there is no rest.
    let more = carousel.stacked - carousel.stack.len();
    for (i, &id) in carousel.stack.iter().enumerate() {
        let corner = rect.min + vec2(padding + (i % 2) as f32 * (cell + padding), padding + (i / 2) as f32 * (cell + padding));
        let place = Rect::from_min_size(corner, Vec2::splat(cell));
        let art = state.artwork(model, id);
        tile_art(&painter, art, "", place, inner, 10.0, 1.0);
        if more > 0 && i + 1 == carousel.stack.len() {
            painter.rect_filled(place, inner, Color32::from_black_alpha(0xB4));
            painter.text(place.center(), Align2::CENTER_CENTER, format!("+{}", more + 1), fonts::semibold(cell * 0.28), theme::TEXT);
        }
    }
    if response.on_hover_text("See all games").clicked() {
        state.set_screen(model, Screen::Library);
    }
}

/// Eases towards the zoomed-in look while a game launches, and back.
pub fn launch_zoom(ui: &Ui, id: i64, launching: bool) -> f32 {
    let t = ui.ctx().animate_bool_with_time(Id::new(("launch zoom", id)), launching, 0.6);
    1.0 + 0.18 * ease_out_cubic(t)
}

/// A tile's picture, or the game's name while there is none.
pub fn tile_art(painter: &egui::Painter, art: Option<(egui::TextureId, Vec2)>, title: &str, rect: Rect, radius: f32, size: f32, zoom: f32) {
    match art {
        Some((texture, dimensions)) => picture(painter, texture, dimensions, rect, radius, true, zoom, Color32::WHITE),
        None => {
            painter.rect_filled(rect, radius, theme::HOVER);
            let title = elided(painter, title, fonts::semibold(size), theme::TEXT_SECONDARY, rect.width() - 2.0 * size, 3);
            let glyph = rect.width() * 0.2;
            let height = glyph + if title.is_empty() { 0.0 } else { size * 0.8 + title.size().y };
            let top = rect.center().y - height / 2.0;
            painter.text(pos2(rect.center().x, top), Align2::CENTER_TOP, "\u{E7FC}", fonts::icon(glyph), theme::TEXT_MUTED);
            let at = pos2(rect.center().x - title.size().x / 2.0, top + glyph + size * 0.8);
            painter.galley(at, title, theme::TEXT_SECONDARY);
        }
    }
    painter.rect_stroke(rect, radius, Stroke::new(1.0_f32, theme::HAIRLINE), StrokeKind::Inside);
}

pub fn launching_cover(painter: &egui::Painter, rect: Rect, radius: f32, size: f32) {
    painter.rect_filled(rect, radius, Color32::from_black_alpha(0xB0));
    painter.text(rect.center(), Align2::CENTER_CENTER, "Starting…", fonts::semibold(size), theme::TEXT);
}

/// What the PC is playing, or the music apps while it is quiet. Sits at the bottom of `side`.
fn music(state: &mut State, ui: &mut Ui, side: Rect, k: f32, model: &mut Model) {
    match model.now_playing.clone() {
        Some(playing) => {
            let icon = state.playing_icon(ui.ctx(), model);
            let cover = state.playing_cover(ui.ctx(), model);
            let painter = ui.painter().clone();
            let rect = Rect::from_min_max(pos2(side.left(), side.bottom() - 136.0 * k), side.max);
            // The buttons come after this one, so they win where they overlap.
            let card = ui.interact(rect, ui.id().with("music card"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            painter.rect(rect, 18.0 * k, theme::GLASS, Stroke::new(1.0_f32, theme::HAIRLINE), StrokeKind::Inside);
            if card.hovered() {
                painter.rect_filled(rect, 18.0 * k, theme::HAIRLINE);
            }
            if card.on_hover_text(format!("Open music ({})", model.label(Action::Music))).clicked() {
                state.modal = Some(MusicPanel::open(model));
            }
            let inset = 16.0 * k;
            let art = Rect::from_min_size(rect.min + Vec2::splat(inset), Vec2::splat(rect.height() - 2.0 * inset));
            cover_or_icon(&painter, cover, icon, playing.is_spotify(), art, 10.0 * k);
            let left = art.right() + 16.0 * k;
            let mut width = rect.right() - inset - left;
            text_elided(&painter, pos2(left, rect.top() + 48.0 * k), Align2::LEFT_CENTER, &playing.artist, fonts::regular(14.0 * k), theme::TEXT_SOFT, width);
            if playing.is_spotify() {
                music::spotify_mark(&painter, pos2(rect.right() - inset - 9.0 * k, rect.top() + 26.0 * k), 9.0 * k);
                width -= 28.0 * k;
            }
            text_elided(&painter, pos2(left, rect.top() + 26.0 * k), Align2::LEFT_CENTER, &playing.title, fonts::semibold(17.0 * k), theme::TEXT, width);

            let middle = pos2((left + rect.right() - inset) / 2.0, rect.bottom() - 14.0 * k - 20.0 * k);
            let play = if playing.playing { Icon::Pause } else { Icon::Play };
            for (id, dx, icon, command, hint) in [
                ("previous", -58.0, Icon::Previous, MediaCommand::Previous, "Previous track"),
                ("play pause", 0.0, play, MediaCommand::TogglePlayPause, if playing.playing { "Pause" } else { "Play" }),
                ("next", 58.0, Icon::Next, MediaCommand::Next, "Next track"),
            ] {
                let button = Rect::from_center_size(middle + vec2(dx * k, 0.0), Vec2::splat(40.0 * k));
                let response = ui.interact(button, ui.id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                let main = dx == 0.0;
                if main || response.hovered() {
                    let fill = if main && !response.hovered() { theme::PILL } else { Color32::from_white_alpha(0x4A) };
                    painter.circle_filled(button.center(), 20.0 * k, fill);
                }
                // A triangle looks off-centre unless it is nudged right.
                let nudge = if icon == Icon::Play { 1.5 * k } else { 0.0 };
                state.icons.paint(&painter, icon, Rect::from_center_size(button.center() + vec2(nudge, 0.0), Vec2::splat(14.0 * k)), theme::TEXT);
                if response.on_hover_text(hint).clicked() {
                    model.media.send(command);
                }
            }
        }
        None => {
            let (button, gap) = (56.0 * k, 10.0 * k);
            let painter = ui.painter().clone();
            let apps = model.music_apps();
            state.selected_music = state.selected_music.min(apps.len().saturating_sub(1));
            let left = side.right() - (apps.len() + 1) as f32 * (button + gap) + gap;
            let mut launch = None;
            for i in 0..=apps.len() {
                let rect = Rect::from_min_size(pos2(left + i as f32 * (button + gap), side.bottom() - button), Vec2::splat(button));
                let response = ui.interact(rect, ui.id().with(("music app", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                painter.rect_filled(rect, 14.0 * k, theme::GLASS);
                painter.rect_filled(rect, 14.0 * k, if response.hovered() { theme::PILL } else { theme::HAIRLINE });
                match apps.get(i) {
                    Some(app) => {
                        if i == state.selected_music && state.music_focused {
                            accent_ring(&painter, rect, 14.0 * k, model.theme.accent, 1.0);
                        }
                        let icon = state.app_icon(ui.ctx(), &app.executable_path);
                        if icon.is_none() && is_spotify(&app.executable_path) {
                            music::spotify_mark(&painter, rect.center(), 15.0 * k);
                        } else {
                            app_icon(&painter, icon, Rect::from_center_size(rect.center(), Vec2::splat(32.0 * k)), 18.0 * k);
                        }
                        if response.on_hover_text(&app.name).clicked() {
                            launch = Some(i);
                        }
                    }
                    None => {
                        painter.text(rect.center(), Align2::CENTER_CENTER, if apps.is_empty() { "\u{E8D6}" } else { "\u{E710}" }, fonts::icon(18.0 * k), theme::TEXT);
                        if response.on_hover_text("Add a music app").clicked() {
                            model.add_music_app_with_dialog();
                        }
                    }
                }
            }
            if let Some(index) = launch {
                state.selected_music = index;
                model.launch_music_app(index);
                if is_spotify(&apps[index].executable_path) {
                    state.modal = Some(MusicPanel::open(model));
                }
            }
        }
    }
}

/// What is playing: its cover, or else the app it plays in.
pub fn cover_or_icon(painter: &egui::Painter, cover: Option<egui::TextureId>, icon: Option<egui::TextureId>, spotify: bool, rect: Rect, radius: f32) {
    if let Some(cover) = cover {
        return music::square_picture(painter, cover, rect, radius);
    }
    painter.rect_filled(rect, radius, theme::PILL);
    if icon.is_none() && spotify {
        return music::spotify_mark(painter, rect.center(), rect.width() * 0.3);
    }
    app_icon(painter, icon, rect.shrink(rect.width() * 0.25), rect.width() * 0.4);
}

fn app_icon(painter: &egui::Painter, icon: Option<egui::TextureId>, rect: Rect, glyph: f32) {
    match icon {
        Some(icon) => {
            painter.image(icon, rect, super::widgets::UNIT, Color32::WHITE);
        }
        None => {
            painter.text(rect.center(), Align2::CENTER_CENTER, "\u{E8D6}", fonts::icon(glyph), theme::TEXT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_line_up_without_overlapping() {
        let big = tile_rect(0.0, 1.0);
        assert_eq!((big.left(), big.width(), big.height(), big.bottom()), (0.0, BIG, BIG, 0.0));
        for i in 0..8 {
            let gap = tile_rect(i as f32 + 1.0, 1.0).left() - tile_rect(i as f32, 1.0).right();
            assert!((gap - GAP).abs() < 0.01, "{gap}");
        }
        assert_eq!(tile_rect(2.0, 0.5).size(), Vec2::splat(SMALL * 0.5));
    }

    #[test]
    fn the_row_fits_between_the_margins() {
        let layout = Layout::new(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0)));
        let stack = tile_rect(crate::model::CAROUSEL_SIDE as f32 + 1.0, layout.scale);
        assert!((stack.right() - layout.columns(0.0, 1.0).width()).abs() < 1.0);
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
