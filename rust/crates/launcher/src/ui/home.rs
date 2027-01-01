//! The game carousel: the selected game's name over its tile, what was played under it, and what is
//! playing on the PC at the right.

use super::music::{self, MusicPanel};
use super::voice::{self, VoicePanel};
use super::widgets::{accent_ring, ease_out_cubic, elided, picture, play_button, skip_nudge, spinner, text_elided};
use super::{fonts, Cmd, Layout, Screen, State};
use crate::input::Action;
use crate::model::{position, Model, Opening};
use crate::services::media::{service_of, MediaCommand, NowPlaying, Service};
use crate::services::theme;
use crate::ui::icons::Icon;
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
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
/// The height of the player.
const PLAYER: f32 = 136.0;
/// How long a new song's cover and name take to appear.
const SONG: f32 = 0.35;

/// How far along the row Home is: 0 has the first game at the left edge, 1 the second one, and so on.
#[derive(Default)]
pub struct CarouselView {
    games: Vec<i64>,
    from: f32,
    to: f32,
    since: Option<Instant>,
    /// The game a press landed on, so a click that slides the carousel can't launch a different one.
    clicked: Option<i64>,
    /// When the selected game last changed.
    revealed: Option<Instant>,
    appeared: Option<Instant>,
    /// The mouse rests on the row, so it shouldn't move by itself.
    hovered: bool,
}

impl CarouselView {
    fn update(&mut self, games: &[i64], to: f32) {
        let now = Instant::now();
        self.appeared.get_or_insert(now);
        if self.games != games {
            // Games came or went: be at the right place instead of racing there.
            self.games = games.to_vec();
            (self.from, self.to, self.since, self.revealed) = (to, to, None, Some(now));
        } else if self.to != to {
            (self.from, self.to) = (self.at(), to);
            (self.since, self.revealed) = (Some(now), Some(now));
        }
    }

    /// Far jumps take a little longer, so they can be followed.
    fn length(&self) -> f32 {
        SLIDE * (1.0 + ((self.to - self.from).abs() / 8.0).min(1.0) * 0.6)
    }

    fn at(&self) -> f32 {
        let t = self.since.map_or(1.0, |at| at.elapsed().as_secs_f32() / self.length());
        self.from + (self.to - self.from) * ease_out_cubic(t)
    }

    fn animating(&self) -> bool {
        let within = |at: Option<Instant>, length: f32| at.is_some_and(|at| at.elapsed().as_secs_f32() < length);
        within(self.since, self.length()) || within(self.revealed, 2.0 * REVEAL) || within(self.appeared, POP_IN)
    }

    /// How far the text for the selected game has faded in. Later parts follow a moment after the first.
    fn reveal(&self, part: u8) -> f32 {
        let since = self.revealed.map_or(1.0, |at| at.elapsed().as_secs_f32());
        ease_out_cubic((since - 0.07 * part as f32) / REVEAL)
    }
}

/// The tile's place relative to the row's bottom-left corner, for a fractional offset from the selected one.
/// The games before it have gone off to the left.
fn tile_rect(offset: f32, scale: f32) -> Rect {
    let size = BIG + (SMALL - BIG) * offset.abs().min(1.0);
    let left = match offset {
        ..=0.0 => (SMALL + GAP) * offset,
        ..=1.0 => (BIG + GAP) * offset,
        _ => BIG + GAP + (offset - 1.0) * (SMALL + GAP),
    };
    Rect::from_min_size(pos2(left, -size) * scale, Vec2::splat(size) * scale)
}

pub fn show(state: &mut State, ui: &mut Ui, model: &mut Model, layout: Layout, commands: &mut Vec<Cmd>) {
    // The page about the selected game rises from below while the row leaves upwards.
    let open = state.details_open;
    let t = ui.ctx().animate_bool_with_time_and_easing(Id::new("details shown"), open, 0.34, egui::emath::easing::cubic_in_out);
    if t > 0.0 {
        if let Some(mut details) = state.details.take() {
            let mut page = super::child(ui, layout.screen, 1.0);
            page.multiply_opacity(t * ui.opacity());
            page.ctx().request_repaint_after(Duration::from_secs(1));
            let lower = Layout { screen: layout.screen.translate(vec2(0.0, 140.0 * (1.0 - t))), ..layout };
            details.show(state, &mut page, model, lower, commands);
            state.details = Some(details);
        }
    } else if !open {
        state.details = None;
    }
    if t < 1.0 {
        let mut row = super::child(ui, layout.screen, 1.0);
        row.multiply_opacity((1.0 - t) * ui.opacity());
        let higher = Layout { screen: layout.screen.translate(vec2(0.0, -140.0 * t)), ..layout };
        games(state, &mut row, model, higher, commands);
    }
}

fn games(state: &mut State, ui: &mut Ui, model: &mut Model, layout: Layout, commands: &mut Vec<Cmd>) {
    let (scale, text) = (layout.scale, layout.text);
    let row = layout.columns(layout.screen.top(), layout.screen.bottom() - BELOW * text);
    let origin = pos2(row.left(), row.bottom());

    let side = Rect::from_min_max(pos2(row.right() - 400.0 * text, row.top()), pos2(row.right(), origin.y - SMALL * scale - 24.0 * scale));
    cards(state, ui, side, text, model);
    let games = model.library.home_games();
    let at = if model.library.at_end { games.len() } else { position(&games, model.library.selected) };
    state.carousel.update(&games, at as f32);
    cycle(state, ui, model);

    let Some(tile) = model.library.selected() else {
        let at = layout.screen.center();
        ui.painter().text(at, Align2::CENTER_BOTTOM, "No games yet", fonts::semibold(34.0 * text), theme::TEXT);
        let hint = format!("Press {} to add one, or scan for games in Settings.", model.label(Action::Secondary));
        ui.painter().text(at + vec2(0.0, 14.0), Align2::CENTER_TOP, hint, fonts::regular(18.0 * text), theme::TEXT_SOFT);
        return;
    };
    let at_end = model.library.at_end;

    // The name sits on the selected tile, as wide as the row lets it be.
    let mut painter = ui.painter().clone();
    let shown = state.carousel.reveal(0);
    painter.multiply_opacity(shown);
    let name = if at_end { "Library" } else { &tile.game.title };
    let title = elided(&painter, name, fonts::bold(46.0 * text), Color32::WHITE, side.left() - row.left() - 48.0 * scale, 1);
    let top = origin.y - BIG * scale - 18.0 * scale - title.size().y;
    painter.galley(pos2(row.left() - 2.0, top + 10.0 * (1.0 - shown)), title, Color32::WHITE);
    if !at_end && model.running_id == Some(tile.game.id) {
        // Breathes, so it is noticed.
        let pulse = 0.65 + 0.35 * (ui.input(|i| i.time) as f32 * 2.4).sin();
        let at = pos2(row.left() + 7.0 * text, top - 14.0 * text);
        painter.circle_filled(at, 5.5 * text, theme::SUCCESS.gamma_multiply(pulse));
        painter.text(at + vec2(16.0 * text, 0.0), Align2::LEFT_CENTER, "Running now", fonts::semibold(17.0 * text), theme::SUCCESS);
        ui.ctx().request_repaint_after(Duration::from_millis(40));
    }

    let facts = if at_end {
        vec![("All your games", model.library.games.len().to_string())]
    } else {
        vec![("Time played", tile.playtime_label()), ("Last played", tile.last_played_label())]
    };
    let mut left = row.left();
    for (i, (label, value)) in facts.into_iter().enumerate() {
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(state.carousel.reveal(1 + i as u8));
        let label = painter.text(pos2(left, layout.hints_y() - 32.0 * text), Align2::LEFT_CENTER, label, fonts::regular(16.0 * text), theme::TEXT_SOFT);
        let value = painter.text(pos2(left, layout.hints_y()), Align2::LEFT_CENTER, value, fonts::semibold(24.0 * text), theme::TEXT);
        left = label.right().max(value.right()) + 48.0 * text;
    }

    tiles(state, ui, model, origin, layout, &games, commands);
    if state.carousel.animating() {
        ui.ctx().request_repaint();
    }
}

fn auto_cycles(model: &Model) -> bool {
    model.settings.home_carousel_auto_cycle_enabled && model.library.home_games().len() > 1
}

/// Moves on to the next game every few seconds, unless something covers the carousel or the mouse is on it.
fn cycle(state: &mut State, ui: &Ui, model: &mut Model) {
    let busy = state.modal.is_some()
        || state.details_open
        || state.music_focused
        || state.carousel.hovered
        || model.running_title.is_some()
        || model.dialog_open;
    if !auto_cycles(model) || busy {
        return state.reset_cycle();
    }
    if state.cycle_started.elapsed() >= CYCLE {
        model.library.cycle_home();
        state.reset_cycle();
    }
    ui.ctx().request_repaint_after(Duration::from_millis(33));
}

fn tiles(state: &mut State, ui: &mut Ui, model: &mut Model, origin: Pos2, layout: Layout, games: &[i64], commands: &mut Vec<Cmd>) {
    let scale = layout.scale;
    let radius = RADIUS * scale;
    let at = state.carousel.at();
    let place_of = |i: usize| tile_rect(i as f32 - at, scale).translate(origin.to_vec2());
    let age = state.carousel.appeared.map_or(1.0, |at| at.elapsed().as_secs_f32() / POP_IN);
    let mut hovered = false;
    // Only what is on the screen, however large the library. The selected tile goes last, on top of its
    // neighbours while they slide.
    let mut order: Vec<usize> = (0..=games.len()).filter(|&i| place_of(i).intersects(layout.screen)).collect();
    order.sort_by(|&a, &b| (b as f32 - at).abs().total_cmp(&(a as f32 - at).abs()));
    for i in order {
        let offset = i as f32 - at;
        let place = place_of(i);
        let Some(&id) = games.get(i) else {
            library_tile(state, ui, model, place, radius, 1.0 - offset.abs().min(1.0));
            continue;
        };
        let response = ui.interact(place, Id::new(("home tile", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        hovered |= response.hovered();
        let pressed = ui.ctx().animate_bool_with_time(response.id.with("press"), response.is_pointer_button_down_on(), 0.1);
        let rect = Rect::from_center_size(place.center(), place.size() * (0.85 + 0.15 * ease_out_cubic(age)) * (1.0 - 0.03 * pressed));

        // On a long jump, covers that only fly past aren't worth loading.
        let near = (i as f32 - state.carousel.to).abs() < 12.0;
        let art = if near { state.artwork(model, id) } else { None };
        let Some(tile) = model.library.get(id) else { continue };
        let mut painter = ui.painter().clone();
        // The ones already passed step back.
        painter.multiply_opacity(age.clamp(0.0, 1.0) * (1.0 - 0.55 * (-offset).clamp(0.0, 1.0)));

        let selected = 1.0 - offset.abs().min(1.0);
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
            if model.library.selected == Some(id) && !model.library.at_end {
                commands.push(Cmd::LaunchSelected);
            }
            state.select(model, id);
            state.reset_cycle();
        }
    }
    state.carousel.hovered = hovered;
}

/// The last stop of the row: the way to all games.
fn library_tile(state: &mut State, ui: &mut Ui, model: &mut Model, rect: Rect, radius: f32, selected: f32) {
    let response = ui.interact(rect, Id::new("home library"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui.painter();
    accent_ring(painter, rect, radius, model.theme.accent, selected);
    painter.rect_filled(rect, radius, theme::SURFACE); // keeps the glow out
    painter.rect_filled(rect, radius, if response.hovered() { theme::PILL } else { theme::HAIRLINE });
    let size = rect.width();
    painter.text(rect.center() - vec2(0.0, size * 0.08), Align2::CENTER_CENTER, "\u{E8F1}", fonts::icon(size * 0.24), theme::TEXT);
    painter.text(rect.center() + vec2(0.0, size * 0.2), Align2::CENTER_CENTER, "All games", fonts::semibold(size * 0.085), theme::TEXT_SOFT);
    if response.clicked() {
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

/// At the bottom of `side`: what the PC is playing, a music app on its way, or the apps to open while it is
/// quiet. Above it the Discord call the user is in.
fn cards(state: &mut State, ui: &mut Ui, side: Rect, k: f32, model: &mut Model) {
    let (ctx, base) = (ui.ctx().clone(), ui.id());
    let ease = |id: &str, on: bool| ctx.animate_bool_with_time_and_easing(base.with(id), on, 0.28, egui::emath::easing::cubic_in_out);
    let (playing, opening) = (model.now_playing.clone(), model.opening.clone());
    let quiet = playing.is_none() && opening.is_none();
    let card = ease("music card shown", !quiet);
    let player = ease("player shown", playing.is_some() && opening.is_none());
    if playing.is_some() {
        state.last_playing.clone_from(&playing);
    }
    if opening.is_some() {
        state.last_opening.clone_from(&opening);
    }

    let height = (56.0 + (PLAYER - 56.0) * card) * k;
    if card < 1.0 {
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(1.0 - card);
        music_apps(state, ui, &painter, side, k, model, quiet);
    }
    if card > 0.0 {
        let rect = Rect::from_min_max(pos2(side.left(), side.bottom() - PLAYER * k), side.max).translate(vec2(0.0, 16.0 * k * (1.0 - card)));
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(card);
        painter.rect(rect, 18.0 * k, theme::GLASS, Stroke::new(1.0_f32, theme::HAIRLINE), StrokeKind::Inside);
        // Leaving, the player stays what it was; arriving, it takes over from the app that was opening.
        if let Some(opening) = state.last_opening.as_ref().filter(|_| player < 1.0 && !quiet) {
            let mut painter = painter.clone();
            painter.multiply_opacity(1.0 - player);
            opening_card(&painter, rect, k, opening);
        }
        if let Some(last) = state.last_playing.clone().filter(|_| player > 0.0) {
            painter.multiply_opacity(player);
            player_card(state, ui, &painter, rect, k, model, &last, !quiet && opening.is_none());
        }
    }

    let call = model.voice.current.clone();
    let shown = ease("call shown", call.is_some());
    if call.is_some() {
        state.last_call.clone_from(&call);
    }
    if let Some(last) = state.last_call.clone().filter(|_| shown > 0.0) {
        let bottom = side.bottom() - height - 16.0 * k;
        let rect = Rect::from_min_max(pos2(side.left(), bottom - voice::CARD * k), pos2(side.right(), bottom));
        let rect = rect.translate(vec2(0.0, 16.0 * k * (1.0 - shown)));
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(shown);
        if voice::call_card(ui, &painter, rect, k, model, &state.covers, &last, call.is_some()) {
            state.modal = Some(VoicePanel::open(model));
        }
    }
}

/// Something is on its way, so there is nothing to press.
fn opening_card(painter: &egui::Painter, rect: Rect, k: f32, opening: &Opening) {
    let inset = 16.0 * k;
    let art = Rect::from_min_size(rect.min + Vec2::splat(inset), Vec2::splat(rect.height() - 2.0 * inset));
    painter.rect_filled(art, 10.0 * k, theme::PILL);
    spinner(painter, art.center(), 32.0 * k, theme::TEXT);
    if !music::service_mark(painter, opening.service, art.center(), 18.0 * k) {
        painter.text(art.center(), Align2::CENTER_CENTER, "\u{E8D6}", fonts::icon(20.0 * k), theme::TEXT);
    }
    let left = art.right() + 16.0 * k;
    let width = rect.right() - inset - left;
    let title = format!("Opening {}…", opening.name);
    text_elided(painter, pos2(left, rect.center().y - 12.0 * k), Align2::LEFT_CENTER, &title, fonts::semibold(17.0 * k), theme::TEXT, width);
    text_elided(painter, pos2(left, rect.center().y + 12.0 * k), Align2::LEFT_CENTER, "Your music will start by itself", fonts::regular(14.0 * k), theme::TEXT_SOFT, width);
}

fn player_card(state: &mut State, ui: &mut Ui, painter: &egui::Painter, rect: Rect, k: f32, model: &mut Model, playing: &NowPlaying, active: bool) {
    let icon = state.playing_icon(ui.ctx(), model);
    let cover = state.playing_cover(ui.ctx(), model);
    let sense = if active { Sense::click() } else { Sense::hover() };
    // The buttons come after this one, so they win where they overlap.
    let card = ui.interact(rect, ui.id().with("music card"), sense).on_hover_cursor(CursorIcon::PointingHand);
    if card.hovered() && active {
        painter.rect_filled(rect, 18.0 * k, theme::HAIRLINE);
    }
    if card.on_hover_text(format!("Open music ({})", model.label(Action::Music))).clicked() {
        state.modal = Some(MusicPanel::open(model));
    }
    let inset = 16.0 * k;
    let art = Rect::from_min_size(rect.min + Vec2::splat(inset), Vec2::splat(rect.height() - 2.0 * inset));
    // A new cover fades in over the old one.
    let fade = state.cover_since.map_or(1.0, |at| ease_out_cubic(at.elapsed().as_secs_f32() / SONG));
    if fade < 1.0 {
        if let Some(old) = &state.old_cover {
            music::square_picture(painter, old.id(), art, 10.0 * k);
        }
        let mut painter = painter.clone();
        painter.multiply_opacity(fade);
        cover_or_icon(&painter, cover, icon, playing.service, art, 10.0 * k);
        ui.ctx().request_repaint();
    } else {
        state.old_cover = None;
        cover_or_icon(painter, cover, icon, playing.service, art, 10.0 * k);
    }

    let song = format!("{}\n{}", playing.title, playing.artist);
    if state.song.as_ref().is_none_or(|(known, _)| *known != song) {
        state.song = Some((song, Instant::now()));
    }
    let since = state.song.as_ref().map_or(SONG, |(_, at)| at.elapsed().as_secs_f32());
    let left = art.right() + 16.0 * k;
    let mut width = rect.right() - inset - left;
    let line = |text: &str, delay: f32, y: f32, font, color, width| {
        let t = ease_out_cubic((since - delay) / SONG);
        let mut painter = painter.clone();
        painter.multiply_opacity(t);
        text_elided(&painter, pos2(left + 12.0 * k * (1.0 - t), rect.top() + y * k), Align2::LEFT_CENTER, text, font, color, width);
    };
    line(&playing.artist, 0.06, 48.0, fonts::regular(14.0 * k), theme::TEXT_SOFT, width);
    if music::service_mark(painter, playing.service, pos2(rect.right() - inset - 9.0 * k, rect.top() + 26.0 * k), 9.0 * k) {
        width -= 28.0 * k;
    }
    line(&playing.title, 0.0, 26.0, fonts::semibold(17.0 * k), theme::TEXT, width);
    if since < SONG + 0.06 {
        ui.ctx().request_repaint();
    }

    let middle = pos2((left + rect.right() - inset) / 2.0, rect.bottom() - 14.0 * k - 20.0 * k);
    for (id, dx, icon, command, hint) in [
        ("previous", -58.0, Icon::Previous, MediaCommand::Previous, "Previous track"),
        ("play pause", 0.0, Icon::Play, MediaCommand::TogglePlayPause, if playing.playing { "Pause" } else { "Play" }),
        ("next", 58.0, Icon::Next, MediaCommand::Next, "Next track"),
    ] {
        let button = Rect::from_center_size(middle + vec2(dx * k, 0.0), Vec2::splat(40.0 * k));
        let response = ui.interact(button, ui.id().with(id), sense).on_hover_cursor(CursorIcon::PointingHand);
        let bright = Color32::from_white_alpha(0x4A);
        if dx == 0.0 {
            play_button(painter, &response, 20.0 * k, playing.playing, if response.hovered() { bright } else { theme::PILL }, theme::TEXT);
        } else {
            if response.hovered() {
                painter.circle_filled(button.center(), 20.0 * k, bright);
            }
            let nudge = 5.0 * k * skip_nudge(ui.ctx(), model.skipped, dx > 0.0);
            state.icons.paint(painter, icon, Rect::from_center_size(button.center() + vec2(nudge, 0.0), Vec2::splat(14.0 * k)), theme::TEXT);
        }
        if response.on_hover_text(hint).clicked() {
            model.control_music(command);
        }
    }
}

fn music_apps(state: &mut State, ui: &mut Ui, painter: &egui::Painter, side: Rect, k: f32, model: &mut Model, active: bool) {
    let (button, gap) = (56.0 * k, 10.0 * k);
    let apps = model.music_apps();
    state.selected_music = state.selected_music.min(apps.len().saturating_sub(1));
    let left = side.right() - (apps.len() + 1) as f32 * (button + gap) + gap;
    let sense = if active { Sense::click() } else { Sense::hover() };
    let mut launch = None;
    for i in 0..=apps.len() {
        let rect = Rect::from_min_size(pos2(left + i as f32 * (button + gap), side.bottom() - button), Vec2::splat(button));
        let response = ui.interact(rect, ui.id().with(("music app", i)), sense).on_hover_cursor(CursorIcon::PointingHand);
        painter.rect_filled(rect, 14.0 * k, theme::GLASS);
        painter.rect_filled(rect, 14.0 * k, if response.hovered() { theme::PILL } else { theme::HAIRLINE });
        match apps.get(i) {
            Some(app) => {
                let chosen = ui.ctx().animate_bool_with_time(ui.id().with(("music app chosen", i)), i == state.selected_music && state.music_focused, 0.14);
                accent_ring(painter, rect, 14.0 * k, model.theme.accent, chosen);
                if !music::service_mark(painter, service_of(&app.executable_path, &app.name), rect.center(), 15.0 * k) {
                    let icon = state.app_icon(ui.ctx(), &app.executable_path);
                    app_icon(painter, icon, Rect::from_center_size(rect.center(), Vec2::splat(32.0 * k)), 18.0 * k);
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
        state.start_music(model);
    }
}

/// What is playing: its cover, or else the app it plays in.
pub fn cover_or_icon(painter: &egui::Painter, cover: Option<egui::TextureId>, icon: Option<egui::TextureId>, service: Service, rect: Rect, radius: f32) {
    if let Some(cover) = cover {
        return music::square_picture(painter, cover, rect, radius);
    }
    painter.rect_filled(rect, radius, theme::PILL);
    if !music::service_mark(painter, service, rect.center(), rect.width() * 0.3) {
        app_icon(painter, icon, rect.shrink(rect.width() * 0.25), rect.width() * 0.4);
    }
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
        for i in -4..8 {
            let gap = tile_rect(i as f32 + 1.0, 1.0).left() - tile_rect(i as f32, 1.0).right();
            assert!((gap - GAP).abs() < 0.01, "{i}: {gap}");
        }
        assert_eq!(tile_rect(2.0, 0.5).size(), Vec2::splat(SMALL * 0.5));
    }

    #[test]
    fn slides_to_the_next_game_but_jumps_when_games_change() {
        let mut view = CarouselView::default();
        view.update(&[1, 2, 3], 0.0);
        assert_eq!(view.at(), 0.0);
        view.update(&[1, 2, 3], 2.0);
        assert!(view.at() < 2.0 && view.animating(), "on its way");
        view.update(&[1, 2], 1.0);
        assert_eq!(view.at(), 1.0);
    }
}
