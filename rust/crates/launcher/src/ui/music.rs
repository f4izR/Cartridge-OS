//! The music panel: what is playing with all its controls, and the user's Spotify to pick from.

use super::covers::Covers;
use super::fonts;
use super::home::cover_or_icon;
use super::icons::Icon;
use super::modals::Outcome;
use super::widgets::{glyph_button, picture, text_elided, ButtonStyle, Kit};
use crate::model::Model;
use crate::services::media::{MediaCommand, NowPlaying, Repeat, TICKS};
use crate::services::spotify::{self, Item, Status, DASHBOARD, REDIRECT};
use crate::services::theme;
use crate::ui::modals::Modal;
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Rect, RichText, Sense, Stroke, StrokeKind, TextureId, Ui, Vec2};
use std::time::{Duration, Instant};

pub const WIDTH: f32 = 440.0;
pub const SPOTIFY_GREEN: Color32 = Color32::from_rgb(0x1E, 0xD7, 0x60);
const ROW: f32 = 60.0;
const SEEK_STEP: i64 = 10 * TICKS;
/// Searches once the typing pauses for this long.
const TYPING_PAUSE: Duration = Duration::from_millis(450);

#[derive(Default)]
pub struct MusicPanel {
    client_id: String,
    query: String,
    typed: Option<Instant>,
    covers: Covers,
}

impl MusicPanel {
    pub fn open(model: &Model) -> Modal {
        model.spotify.load();
        Modal::Music(Box::default())
    }

    pub fn show(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model, art: Option<TextureId>) -> Outcome {
        let mut outcome = Outcome::Keep;
        let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        let mark = pos2(header.left() + 11.0, header.center().y);
        spotify_mark(ui.painter(), mark, 11.0);
        ui.painter().text(mark + vec2(22.0, 0.0), Align2::LEFT_CENTER, "Spotify", fonts::semibold(18.0), theme::TEXT);
        let close = Rect::from_center_size(header.right_center() - vec2(12.0, 0.0), Vec2::splat(32.0));
        if glyph_button(ui, "close", close, "\u{E711}", 13.0, theme::TEXT_SOFT, Some(theme::HOVER)).on_hover_text("Close").clicked() {
            outcome = Outcome::Close;
        }
        ui.add_space(16.0);

        match model.now_playing.clone() {
            Some(playing) => now_playing(ui, kit, model, &playing, art),
            None => {
                label(ui, "Nothing is playing.", 14.5, theme::TEXT_SECONDARY);
                if model.music.status != Status::Connected && spotify::installed().is_some() {
                    ui.add_space(10.0);
                    if kit.button(ui, "Start Spotify", ButtonStyle::Primary) {
                        model.start_spotify();
                    }
                }
            }
        }
        ui.add_space(16.0);
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(line, 0.0, theme::BORDER);
        ui.add_space(14.0);

        if let Some(error) = &model.music.error {
            label(ui, error, 14.0, theme::ERROR);
            ui.add_space(10.0);
        }
        match model.music.status {
            Status::Connected => self.library(ui, kit, model),
            Status::SigningIn => {
                label(ui, "Finish signing in to Spotify in your browser.", 14.5, theme::TEXT);
                ui.add_space(12.0);
                if kit.button(ui, "Cancel", ButtonStyle::Secondary) {
                    model.spotify.cancel();
                }
            }
            Status::NotConnected => self.connect(ui, kit, model),
        }
        outcome
    }

    /// Spotify hands out keys per person, so the user makes their own once.
    fn connect(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model) {
        label(ui, "Pick songs from here", 16.0, theme::TEXT);
        ui.add_space(4.0);
        label(ui, "To show your playlists and search, Spotify needs a free app key of your own. You only do this once, and it needs Spotify Premium.", 14.0, theme::TEXT_SECONDARY);
        ui.add_space(12.0);
        label(ui, "1.  Create an app on Spotify's developer page, with Web API ticked.", 14.0, theme::TEXT);
        ui.add_space(8.0);
        if kit.button(ui, "Open Spotify's Page", ButtonStyle::Secondary) {
            model.open_url(DASHBOARD);
        }
        ui.add_space(12.0);
        label(ui, "2.  Give it this Redirect URI:", 14.0, theme::TEXT);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 90.0, 38.0), Sense::hover());
            ui.painter().rect(rect, 8.0, theme::RAISED, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
            text_elided(ui.painter(), rect.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, REDIRECT, fonts::regular(14.0), theme::TEXT, rect.width() - 24.0);
            if kit.button(ui, "Copy", ButtonStyle::Secondary) {
                ui.ctx().copy_text(REDIRECT.into());
                model.show_status("Copied the Redirect URI.");
            }
        });
        ui.add_space(12.0);
        label(ui, "3.  Paste its Client ID here:", 14.0, theme::TEXT);
        ui.add_space(8.0);
        let width = ui.available_width();
        let field = kit.text_field(ui, "client id", &mut self.client_id, width);
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(12.0);
        let valid = spotify::is_client_id(&self.client_id);
        if kit.button_sized(ui, "Connect Spotify", ButtonStyle::Primary, None, valid) || (entered && valid) {
            model.spotify.sign_in(&self.client_id);
        }
    }

    fn library(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model) {
        let width = ui.available_width();
        let field = kit.text_field(ui, "search", &mut self.query, width);
        if self.query.is_empty() && !field.has_focus() {
            ui.painter().text(field.rect.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, "Search songs and playlists", fonts::regular(kit.text), theme::TEXT_MUTED);
        }
        if field.changed() {
            self.typed = Some(Instant::now());
        }
        let query = self.query.trim();
        if query.is_empty() {
            model.music.query.clear();
            model.music.results = None;
        } else if let Some(typed) = self.typed {
            let left = TYPING_PAUSE.saturating_sub(typed.elapsed());
            if left.is_zero() {
                self.typed = None;
                if model.music.query != query {
                    model.music.query = query.to_owned();
                    model.spotify.search(query);
                }
            } else {
                ui.ctx().request_repaint_after(left);
            }
        }
        ui.add_space(10.0);

        // A fixed height, so the panel doesn't jump about while things load.
        let height = (ui.ctx().content_rect().height() - 460.0).clamp(150.0, 440.0);
        let music = &model.music;
        let sections: Vec<(&str, &[Item])> = match &music.results {
            Some(results) => vec![("Results", results)],
            None => vec![("Recently played", &music.recent), ("Your playlists", &music.playlists)],
        };
        let mut play = None;
        egui::ScrollArea::vertical().max_height(height).auto_shrink([false, false]).show(ui, |ui| {
            let mut empty = true;
            for (title, items) in sections.into_iter().filter(|(_, items)| !items.is_empty()) {
                empty = false;
                label(ui, title, 15.0, theme::TEXT);
                ui.add_space(6.0);
                for (i, item) in items.iter().enumerate() {
                    let cover = item.image.as_ref().and_then(|url| self.covers.get(ui.ctx(), model, url));
                    if row(ui, kit, (title, i), item, cover) {
                        play = Some(item.uri.clone());
                    }
                }
                ui.add_space(12.0);
            }
            if empty {
                let text = match (&music.results, music.loading) {
                    (Some(_), _) => "Nothing found.",
                    (None, true) => "Loading your music…",
                    (None, false) => "Nothing here yet.",
                };
                label(ui, text, 14.5, theme::TEXT_SECONDARY);
            }
        });
        if let Some(uri) = play {
            model.spotify.play(&uri);
        }
        ui.add_space(10.0);
        if kit.button(ui, "Disconnect", ButtonStyle::Secondary) {
            model.spotify.sign_out();
        }
    }

}

pub fn label(ui: &mut Ui, text: &str, size: f32, color: Color32) {
    let font = if size >= 15.0 { fonts::semibold(size) } else { fonts::regular(size) };
    ui.label(RichText::new(text).font(font).color(color));
}

fn now_playing(ui: &mut Ui, kit: &mut Kit, model: &mut Model, playing: &NowPlaying, art: Option<TextureId>) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
    let cover = Rect::from_min_size(row.min, Vec2::splat(84.0));
    cover_or_icon(ui.painter(), art, None, playing.is_spotify(), cover, 10.0);
    let text = pos2(cover.right() + 16.0, cover.center().y);
    let width = row.right() - text.x;
    text_elided(ui.painter(), text - vec2(0.0, 13.0), Align2::LEFT_CENTER, &playing.title, fonts::semibold(18.0), theme::TEXT, width);
    text_elided(ui.painter(), text + vec2(0.0, 13.0), Align2::LEFT_CENTER, &playing.artist, fonts::regular(14.5), theme::TEXT_SECONDARY, width);
    ui.add_space(14.0);

    let accent = kit.theme.accent;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    let toggle = |on: bool| if on { accent } else { theme::TEXT_SOFT };
    let play = if playing.playing { Icon::Pause } else { Icon::Play };
    let mut buttons = vec![
        ("previous", -62.0, Err(Icon::Previous), theme::TEXT, MediaCommand::Previous, "Previous track"),
        ("play", 0.0, Err(play), theme::BACKGROUND, MediaCommand::TogglePlayPause, if playing.playing { "Pause" } else { "Play" }),
        ("next", 62.0, Err(Icon::Next), theme::TEXT, MediaCommand::Next, "Next track"),
    ];
    if let Some(on) = playing.shuffle {
        buttons.insert(0, ("shuffle", -124.0, Ok("\u{E8B1}"), toggle(on), MediaCommand::Shuffle(!on), if on { "Shuffle is on" } else { "Shuffle is off" }));
    }
    if let Some(mode) = playing.repeat {
        let (glyph, hint) = match mode {
            Repeat::Off => ("\u{E8EE}", "Repeat is off"),
            Repeat::All => ("\u{E8EE}", "Repeating everything"),
            Repeat::Track => ("\u{E8ED}", "Repeating this song"),
        };
        buttons.push(("repeat", 124.0, Ok(glyph), toggle(mode != Repeat::Off), MediaCommand::Repeat(mode.next()), hint));
    }
    for (name, dx, picture, color, command, hint) in buttons {
        let main = dx == 0.0;
        let radius = if main { 24.0 } else { 20.0 };
        let rect = Rect::from_center_size(row.center() + vec2(dx, 0.0), Vec2::splat(2.0 * radius));
        let id = ui.id().with(name);
        if main {
            kit.nav.prefer(id);
        }
        let (response, clicked) = kit.interact(ui, id, rect, radius);
        if main {
            ui.painter().circle_filled(rect.center(), radius, if response.hovered() { Color32::WHITE } else { theme::TEXT });
        } else if response.hovered() {
            ui.painter().circle_filled(rect.center(), radius, theme::HOVER);
        }
        match picture {
            Ok(glyph) => {
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, fonts::icon(17.0), color);
            }
            Err(icon) => {
                let nudge = if icon == Icon::Play { 1.5 } else { 0.0 };
                kit.icons.paint(ui.painter(), icon, Rect::from_center_size(rect.center() + vec2(nudge, 0.0), Vec2::splat(16.0)), color);
            }
        }
        response.on_hover_text(hint);
        if clicked {
            model.media.send(command);
        }
    }

    if let Some(timeline) = playing.timeline {
        ui.add_space(10.0);
        let position = timeline.position(playing.playing);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let font = fonts::regular(12.5);
        ui.painter().text(row.left_center(), Align2::LEFT_CENTER, clock(position), font.clone(), theme::TEXT_SECONDARY);
        ui.painter().text(row.right_center(), Align2::RIGHT_CENTER, clock(timeline.end), font, theme::TEXT_SECONDARY);
        let bar = row.shrink2(vec2(46.0, 0.0));
        let line = Rect::from_center_size(bar.center(), vec2(bar.width(), 4.0));
        ui.painter().rect_filled(line, 2.0, theme::BORDER);
        let done = line.width() * (position as f64 / timeline.end as f64) as f32;
        ui.painter().rect_filled(Rect::from_min_size(line.min, vec2(done, 4.0)), 2.0, theme::TEXT);
        if timeline.can_seek {
            let id = ui.id().with("seek");
            let response = ui.interact(bar, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            kit.nav.item(ui, id, bar, true);
            if kit.nav.shows_focus(id) {
                super::widgets::focus_ring(ui.painter(), bar, 8.0, accent);
            }
            let step = kit.nav.adjustment(id) as i64;
            let target = match response.interact_pointer_pos().filter(|_| response.clicked()) {
                Some(at) => Some((timeline.end as f64 * ((at.x - line.left()) / line.width()).clamp(0.0, 1.0) as f64) as i64),
                None if step != 0 => Some((position + step * SEEK_STEP).clamp(0, timeline.end)),
                None => None,
            };
            if let Some(target) = target {
                model.media.send(MediaCommand::Seek(target));
            }
        }
        if playing.playing {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }
}

/// One song or playlist. True when it was picked.
fn row(ui: &mut Ui, kit: &mut Kit, salt: (&str, usize), item: &Item, cover: Option<TextureId>) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 12.0, ROW), Sense::hover());
    let id = ui.id().with(salt);
    let (response, clicked) = kit.interact(ui, id, rect.shrink(4.0), 10.0);
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect.shrink(2.0), 10.0, theme::HOVER);
    }
    let square = Rect::from_center_size(rect.left_center() + vec2(32.0, 0.0), Vec2::splat(44.0));
    cover_or_icon(painter, cover, None, false, square, 6.0);
    let text = pos2(square.right() + 12.0, rect.center().y);
    let width = rect.right() - 10.0 - text.x;
    text_elided(painter, text - vec2(0.0, 9.0), Align2::LEFT_CENTER, &item.title, fonts::semibold(15.0), theme::TEXT, width);
    text_elided(painter, text + vec2(0.0, 10.0), Align2::LEFT_CENTER, &item.subtitle, fonts::regular(13.0), theme::TEXT_SECONDARY, width);
    clicked
}

/// Spotify's round mark, for places without a cover or the app's own icon.
pub fn spotify_mark(painter: &egui::Painter, centre: egui::Pos2, radius: f32) {
    painter.circle_filled(centre, radius, SPOTIFY_GREEN);
    for (y, half, width) in [(-0.28, 0.58, 0.17), (0.04, 0.48, 0.145), (0.32, 0.38, 0.12)] {
        let points = (0..=12)
            .map(|i| {
                let t = i as f32 / 6.0 - 1.0;
                centre + vec2(t * half, y + 0.13 * t * t + 0.05 * t - 0.03) * radius
            })
            .collect();
        painter.add(egui::Shape::line(points, Stroke::new(width * radius, theme::BACKGROUND)));
    }
}

/// `3:07`
fn clock(ticks: i64) -> String {
    let seconds = ticks / TICKS;
    match seconds / 3600 {
        0 => format!("{}:{:02}", seconds / 60, seconds % 60),
        hours => format!("{hours}:{:02}:{:02}", seconds / 60 % 60, seconds % 60),
    }
}

/// Shared with Home's card.
pub fn square_picture(painter: &egui::Painter, texture: TextureId, rect: Rect, radius: f32) {
    picture(painter, texture, Vec2::splat(1.0), rect, radius, true, 1.0, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_like_a_player() {
        assert_eq!([0, 9, 187, 3661].map(|s| clock(s * TICKS)), ["0:00", "0:09", "3:07", "1:01:01"]);
    }
}
