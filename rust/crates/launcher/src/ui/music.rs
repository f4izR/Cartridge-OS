//! The music panel: what is playing with all its controls, and the user's Spotify or YouTube Music to pick
//! from. Connecting them is done in Settings.

use super::covers::Covers;
use super::fonts;
use super::home::cover_or_icon;
use super::icons::Icon;
use super::modals::Outcome;
use super::widgets::{appear, glyph_button, picture, play_button, skip_nudge, spinner, text_elided, ButtonStyle, Kit};
use crate::model::{Model, Songs};
use crate::services::media::{MediaCommand, NowPlaying, Repeat, Service, TICKS};
use crate::services::spotify::{Item, Status};
use crate::services::{theme, youtube};
use crate::ui::modals::Modal;
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Rect, RichText, Sense, Stroke, TextureId, Ui, Vec2};
use std::time::{Duration, Instant};

pub const WIDTH: f32 = 440.0;
pub const SPOTIFY_GREEN: Color32 = Color32::from_rgb(0x1E, 0xD7, 0x60);
const YOUTUBE_RED: Color32 = Color32::from_rgb(0xFF, 0x00, 0x33);
const ROW: f32 = 60.0;
const SEEK_STEP: i64 = 10 * TICKS;
/// Searches once the typing pauses for this long.
const TYPING_PAUSE: Duration = Duration::from_millis(450);

/// Pictures for what is playing.
#[derive(Debug, Clone, Copy, Default)]
pub struct Art {
    pub cover: Option<TextureId>,
    /// The playing app's own.
    pub icon: Option<TextureId>,
}

pub struct MusicPanel {
    /// Whose songs are listed, and whose player is shown.
    source: Service,
    /// The user switched to it, so nothing else is shown in its place.
    picked: bool,
    /// The YouTube Music playlist whose songs are listed, with its name.
    playlist: Option<(String, String)>,
    switched: Instant,
    query: String,
    typed: Option<Instant>,
    covers: Covers,
}

impl MusicPanel {
    pub fn open(model: &Model) -> Modal {
        let playing = model.now_playing.as_ref().map_or(Service::Other, |p| p.service);
        let source = match playing {
            Service::Other if model.music.status != Status::Connected && model.has_youtube_music() => Service::YouTubeMusic,
            Service::Other => Service::Spotify,
            known => known,
        };
        Self::open_at(model, source)
    }

    pub fn open_at(model: &Model, source: Service) -> Modal {
        model.spotify.load();
        Modal::Music(Box::new(Self { source, picked: false, playlist: None, switched: Instant::now(), query: String::new(), typed: None, covers: Covers::default() }))
    }

    pub fn show(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model, art: Art) -> Outcome {
        let mut outcome = Outcome::Keep;
        let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        let mark = pos2(header.left() + 11.0, header.center().y);
        let wanted = |service: Service| service == self.source || (service == Service::Other && !self.picked);
        let playing = model.now_playing.clone().filter(|p| wanted(p.service));
        let (service, name) = match (&playing, &model.opening) {
            (_, Some(opening)) => (opening.service, opening.name.as_str()),
            (Some(playing), None) => (playing.service, playing.name.as_str()),
            (None, None) if self.source == Service::YouTubeMusic => (self.source, youtube::NAME),
            (None, None) => (self.source, "Spotify"),
        };
        if !service_mark(ui.painter(), service, mark, 11.0) {
            match art.icon.filter(|_| playing.is_some()) {
                Some(icon) => square_picture(ui.painter(), icon, Rect::from_center_size(mark, Vec2::splat(22.0)), 4.0),
                None => drop(ui.painter().text(mark, Align2::CENTER_CENTER, "\u{E8D6}", fonts::icon(18.0), theme::TEXT)),
            }
        }
        text_elided(ui.painter(), mark + vec2(22.0, 0.0), Align2::LEFT_CENTER, name, fonts::semibold(18.0), theme::TEXT, header.width() - 80.0);
        let close = Rect::from_center_size(header.right_center() - vec2(12.0, 0.0), Vec2::splat(32.0));
        if glyph_button(ui, "close", close, "\u{E711}", 13.0, theme::TEXT_SOFT, Some(theme::HOVER)).on_hover_text("Close").clicked() {
            outcome = Outcome::Close;
        }
        ui.add_space(16.0);

        if let Some(opening) = &model.opening {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
            spinner(ui.painter(), row.left_center() + vec2(14.0, 0.0), 11.0, theme::TEXT);
            let text = format!("Opening {}…", opening.name);
            ui.painter().text(row.left_center() + vec2(40.0, 0.0), Align2::LEFT_CENTER, text, fonts::semibold(16.0), theme::TEXT);
        } else if let Some(playing) = playing {
            now_playing(ui, kit, model, &playing, art);
        } else {
            let text = match self.source {
                Service::YouTubeMusic => "Pick a playlist below to start.",
                _ if model.has_spotify() => "Spotify isn't playing anything.",
                _ => "Nothing is playing.",
            };
            label(ui, text, 14.5, theme::TEXT_SECONDARY);
            if self.source == Service::Spotify && model.has_spotify() {
                ui.add_space(10.0);
                if kit.button(ui, "Start Spotify", ButtonStyle::Primary) {
                    model.start_spotify();
                }
            }
        }
        ui.add_space(16.0);
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(line, 0.0, theme::BORDER);
        ui.add_space(14.0);

        if model.has_spotify() && (model.has_youtube_music() || self.source == Service::YouTubeMusic) {
            self.sources(ui, kit, model);
            ui.add_space(14.0);
        }
        let id = ui.id();
        ui.scope_builder(egui::UiBuilder::new().id(id), |ui| {
            appear(ui, self.switched, 0.22);
            match self.source {
                Service::YouTubeMusic => self.youtube(ui, kit, model, &mut outcome),
                _ => self.spotify(ui, kit, model, &mut outcome),
            }
        });
        outcome
    }

    /// Two halves of a pill, when there are two to pick from.
    fn sources(&mut self, ui: &mut Ui, kit: &mut Kit, model: &Model) {
        let start_here = model.now_playing.is_none();
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let second = self.source == Service::YouTubeMusic;
        let t = ui.ctx().animate_bool_with_time_and_easing(ui.id().with("source"), second, 0.2, egui::emath::easing::cubic_out);
        ui.painter().rect_filled(bar, 20.0, theme::RAISED);
        let half = vec2(bar.width() / 2.0, bar.height());
        ui.painter().rect_filled(Rect::from_min_size(bar.min + vec2(half.x * t, 0.0), half).shrink(3.0), 17.0, theme::BORDER);
        for (i, (service, name)) in [(Service::Spotify, "Spotify"), (Service::YouTubeMusic, youtube::NAME)].into_iter().enumerate() {
            let rect = Rect::from_min_size(bar.min + vec2(half.x * i as f32, 0.0), half);
            let id = ui.id().with(name);
            if start_here && self.source == service {
                kit.nav.prefer(id);
            }
            let (_, clicked) = kit.interact(ui, id, rect.shrink(3.0), 17.0);
            let color = if self.source == service { theme::TEXT } else { theme::TEXT_SECONDARY };
            let text = ui.painter().layout_no_wrap(name.into(), fonts::semibold(14.5), color);
            let left = rect.center().x - (text.size().x + 24.0) / 2.0;
            service_mark(ui.painter(), service, pos2(left + 8.0, rect.center().y), 8.0);
            ui.painter().galley(pos2(left + 24.0, rect.center().y - text.size().y / 2.0), text, color);
            if clicked && self.source != service {
                (self.source, self.picked, self.switched) = (service, true, Instant::now());
                // Its player comes along, if it is open.
                model.media.send(MediaCommand::Prefer(Some(service)));
            }
        }
    }

    fn spotify(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model, outcome: &mut Outcome) {
        if let Some(error) = &model.music.error {
            label(ui, error, 14.0, theme::ERROR);
            ui.add_space(10.0);
        }
        match model.music.status {
            Status::Connected => self.library(ui, kit, model),
            Status::SigningIn => label(ui, "Finish signing in to Spotify in your browser.", 14.5, theme::TEXT),
            Status::NotConnected => {
                label(ui, "Pick songs from here", 16.0, theme::TEXT);
                ui.add_space(4.0);
                label(ui, "Connect Spotify in Settings to see your playlists and search. It needs Spotify Premium.", 14.0, theme::TEXT_SECONDARY);
                ui.add_space(14.0);
                if kit.button(ui, "Open Settings", ButtonStyle::Secondary) {
                    *outcome = Outcome::MusicSettings;
                }
            }
        }
    }

    /// The songs of one playlist.
    fn songs(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model, id: &str, name: &str) {
        let (row_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        let back_id = ui.id().with("all playlists");
        kit.nav.prefer(back_id);
        let (response, back) = kit.interact(ui, back_id, row_rect, 10.0);
        if response.hovered() {
            ui.painter().rect_filled(row_rect, 10.0, theme::HOVER);
        }
        ui.painter().text(row_rect.left_center() + vec2(16.0, 0.0), Align2::CENTER_CENTER, "\u{E72B}", fonts::icon(13.0), theme::TEXT_SOFT);
        text_elided(ui.painter(), row_rect.left_center() + vec2(34.0, 0.0), Align2::LEFT_CENTER, name, fonts::semibold(15.0), theme::TEXT, row_rect.width() - 44.0);
        ui.add_space(8.0);
        let mut play = None;
        let count = match model.songs.get(id) {
            Some(Some(Songs::Found(songs))) => {
                let most = (ui.ctx().content_rect().height() - 560.0).clamp(150.0, 380.0);
                egui::ScrollArea::vertical().id_salt(("songs", id)).max_height(most).show(ui, |ui| {
                    for (i, song) in songs.iter().enumerate() {
                        let cover = self.covers.get(ui.ctx(), model, &song.image);
                        let item = Item { title: song.title.clone(), subtitle: song.artist.clone(), uri: String::new(), image: None };
                        if row(ui, kit, ("song", i), &item, cover, Service::YouTubeMusic) {
                            play = Some(Some(song.id.clone()));
                        }
                    }
                });
                songs.len()
            }
            Some(Some(Songs::Hidden)) => {
                label(ui, "YouTube only shares the songs of public playlists. This one plays all the same.", 14.0, theme::TEXT_SECONDARY);
                0
            }
            _ => {
                let (place, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
                spinner(ui.painter(), place.left_center() + vec2(14.0, 0.0), 11.0, theme::TEXT);
                0
            }
        };
        if count >= youtube::MOST_SONGS {
            ui.add_space(8.0);
            label(ui, "YouTube shares the first 15 songs. Play All goes on to the rest.", 13.0, theme::TEXT_MUTED);
        }
        ui.add_space(12.0);
        if kit.button(ui, "Play All", ButtonStyle::Primary) {
            play = Some(None);
        }
        if let Some(song) = play {
            model.play_on_youtube(id, song.as_deref());
        }
        if back {
            (self.playlist, self.switched) = (None, Instant::now());
        }
    }

    fn youtube(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model, outcome: &mut Outcome) {
        if let Some((id, name)) = self.playlist.clone() {
            return self.songs(ui, kit, model, &id, &name);
        }
        label(ui, "Your playlists", 15.0, theme::TEXT);
        ui.add_space(6.0);
        let playlists: Vec<_> = std::iter::once(youtube::liked()).chain(model.settings.youtube_playlists.iter().cloned()).collect();
        let most = (ui.ctx().content_rect().height() - 520.0).clamp(150.0, 380.0);
        let mut play = None;
        egui::ScrollArea::vertical().id_salt("youtube").max_height(most).show(ui, |ui| {
            for (i, playlist) in playlists.iter().enumerate() {
                let cover = playlist.image.as_ref().and_then(|url| self.covers.get(ui.ctx(), model, url));
                let about = if i == 0 { "Every song you liked" } else { "Playlist" };
                let item = Item { title: playlist.title.clone(), subtitle: about.into(), uri: String::new(), image: None };
                if row(ui, kit, ("playlist", i), &item, cover, Service::YouTubeMusic) {
                    play = Some((playlist.id.clone(), playlist.title.clone()));
                }
            }
        });
        if let Some((id, name)) = play {
            model.look_up_songs(&id);
            (self.playlist, self.switched) = (Some((id, name)), Instant::now());
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if kit.button(ui, "Add Playlists", ButtonStyle::Secondary) {
                *outcome = Outcome::MusicSettings;
            }
            if kit.button(ui, "Open YouTube Music", ButtonStyle::Secondary) {
                model.open_youtube_music();
            }
        });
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
        let height = (ui.ctx().content_rect().height() - 480.0).clamp(150.0, 440.0);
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
                    if row(ui, kit, (title, i), item, cover, Service::Other) {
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
    }
}

pub fn label(ui: &mut Ui, text: &str, size: f32, color: Color32) {
    let font = if size >= 15.0 { fonts::semibold(size) } else { fonts::regular(size) };
    ui.label(RichText::new(text).font(font).color(color));
}

fn now_playing(ui: &mut Ui, kit: &mut Kit, model: &mut Model, playing: &NowPlaying, art: Art) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
    let cover = Rect::from_min_size(row.min, Vec2::splat(84.0));
    cover_or_icon(ui.painter(), art.cover, art.icon, playing.service, cover, 10.0);
    let text = pos2(cover.right() + 16.0, cover.center().y);
    let width = row.right() - text.x;
    text_elided(ui.painter(), text - vec2(0.0, 13.0), Align2::LEFT_CENTER, &playing.title, fonts::semibold(18.0), theme::TEXT, width);
    text_elided(ui.painter(), text + vec2(0.0, 13.0), Align2::LEFT_CENTER, &playing.artist, fonts::regular(14.5), theme::TEXT_SECONDARY, width);
    ui.add_space(14.0);

    let accent = kit.theme.accent;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
    let toggle = |on: bool| if on { accent } else { theme::TEXT_SOFT };
    let mut buttons = vec![
        ("previous", -62.0, Err(Icon::Previous), theme::TEXT, MediaCommand::Previous, "Previous track"),
        ("play", 0.0, Err(Icon::Play), theme::BACKGROUND, MediaCommand::TogglePlayPause, if playing.playing { "Pause" } else { "Play" }),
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
        if !main && response.hovered() {
            ui.painter().circle_filled(rect.center(), radius, theme::HOVER);
        }
        match picture {
            _ if main => {
                let fill = if response.hovered() { Color32::WHITE } else { theme::TEXT };
                play_button(ui.painter(), &response, radius, playing.playing, fill, color);
            }
            Ok(glyph) => {
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, fonts::icon(17.0), color);
            }
            Err(icon) => {
                let nudge = 5.0 * skip_nudge(ui.ctx(), model.skipped, icon == Icon::Next);
                kit.icons.paint(ui.painter(), icon, Rect::from_center_size(rect.center() + vec2(nudge, 0.0), Vec2::splat(16.0)), color);
            }
        }
        response.on_hover_text(hint);
        if clicked {
            model.control_music(command);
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
                let ring = kit.nav.ring(ui.ctx(), id, bar);
                super::widgets::focus_ring(ui.painter(), ring, 8.0, accent);
            }
            let step = kit.nav.adjustment(id) as i64;
            let target = match response.interact_pointer_pos().filter(|_| response.clicked()) {
                Some(at) => Some((timeline.end as f64 * ((at.x - line.left()) / line.width()).clamp(0.0, 1.0) as f64) as i64),
                None if step != 0 => Some((position + step * SEEK_STEP).clamp(0, timeline.end)),
                None => None,
            };
            if let Some(target) = target {
                model.control_music(MediaCommand::Seek(target));
            }
        }
        if playing.playing {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }
}

/// One song or playlist. True when it was picked.
fn row(ui: &mut Ui, kit: &mut Kit, salt: (&str, usize), item: &Item, cover: Option<TextureId>, service: Service) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width() - 12.0, ROW), Sense::hover());
    let id = ui.id().with(salt);
    let (response, clicked) = kit.interact(ui, id, rect.shrink(4.0), 10.0);
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect.shrink(2.0), 10.0, theme::HOVER);
    }
    let square = Rect::from_center_size(rect.left_center() + vec2(32.0, 0.0), Vec2::splat(44.0));
    cover_or_icon(painter, cover, None, service, square, 6.0);
    let text = pos2(square.right() + 12.0, rect.center().y);
    let width = rect.right() - 10.0 - text.x;
    text_elided(painter, text - vec2(0.0, 9.0), Align2::LEFT_CENTER, &item.title, fonts::semibold(15.0), theme::TEXT, width);
    text_elided(painter, text + vec2(0.0, 10.0), Align2::LEFT_CENTER, &item.subtitle, fonts::regular(13.0), theme::TEXT_SECONDARY, width);
    clicked
}

/// The mark of a service that has one here. False for the rest.
pub fn service_mark(painter: &egui::Painter, service: Service, centre: egui::Pos2, radius: f32) -> bool {
    match service {
        Service::Spotify => spotify_mark(painter, centre, radius),
        Service::YouTubeMusic => youtube_mark(painter, centre, radius),
        Service::Other => return false,
    }
    true
}

/// YouTube Music's: a play arrow in a ring.
fn youtube_mark(painter: &egui::Painter, centre: egui::Pos2, radius: f32) {
    painter.circle_filled(centre, radius, YOUTUBE_RED);
    painter.circle_stroke(centre, radius * 0.56, Stroke::new((radius * 0.1).max(1.0), Color32::WHITE));
    let arrow = [vec2(-0.19, -0.3), vec2(0.32, 0.0), vec2(-0.19, 0.3)].map(|v| centre + v * radius);
    painter.add(egui::Shape::convex_polygon(arrow.to_vec(), Color32::WHITE, Stroke::NONE));
}

/// Spotify's round mark, for places without a cover or the app's own icon.
fn spotify_mark(painter: &egui::Painter, centre: egui::Pos2, radius: f32) {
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
