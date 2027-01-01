//! A game's trailers and screenshots, filling the window.

use super::covers::Covers;
use super::widgets::{appear, glyph_button, picture, play_button, skip_nudge, spinner, text_elided, vertical_gradient};
use super::modals::Outcome;
use super::{fonts, header};
use crate::input::Action;
use crate::model::Model;
use crate::services::theme;
use crate::services::video::{State, Video};
use cartridge_core::game_info::GameInfo;
use egui::{pos2, vec2, Align2, Color32, Context, CursorIcon, Id, Order, Rect, Sense, TextureHandle, TextureOptions, Ui, Vec2};
use std::time::{Duration, Instant};

/// The bar at the bottom goes away this long after the last button or mouse movement.
const REST: Duration = Duration::from_millis(2600);

#[derive(Clone)]
pub enum Item {
    Trailer { title: String, picture: String, stream: String },
    Screenshot { small: String, full: String },
}

/// Trailers first.
pub fn items(info: &GameInfo) -> Vec<Item> {
    let trailers = info.trailers.iter().map(|t| Item::Trailer { title: t.title.clone(), picture: t.picture.clone(), stream: t.stream.clone() });
    let screenshots = info.screenshots.iter().map(|s| Item::Screenshot { small: s.small.clone(), full: s.full.clone() });
    trailers.chain(screenshots).collect()
}

pub struct Viewer {
    items: Vec<Item>,
    at: usize,
    video: Option<Video>,
    frame: Option<TextureHandle>,
    covers: Covers,
    turned: (Instant, bool),
    touched: Instant,
}

impl Viewer {
    /// `covers` already has the small pictures, which stand in while the large ones load.
    pub fn new(items: Vec<Item>, at: usize, covers: Covers) -> Self {
        Self { items, at, video: None, frame: None, covers, turned: (Instant::now(), true), touched: Instant::now() }
    }

    fn turn(&mut self, forward: bool) {
        let next = if forward { self.at + 1 } else { self.at.wrapping_sub(1) };
        self.touched = Instant::now();
        if next < self.items.len() {
            (self.at, self.turned) = (next, (Instant::now(), forward));
            (self.video, self.frame) = (None, None);
        }
    }

    pub fn handle(&mut self, action: Action) -> bool {
        match action {
            Action::Left | Action::PreviousTab => self.turn(false),
            Action::Right | Action::NextTab => self.turn(true),
            Action::Confirm => self.toggle(),
            Action::Up | Action::Down => self.touched = Instant::now(),
            _ => return false,
        }
        true
    }

    fn toggle(&mut self) {
        self.touched = Instant::now();
        if let Some(video) = &self.video {
            if video.state() == State::Ended {
                (self.video, self.frame) = (None, None); // from the start again
            } else {
                video.toggle();
            }
        }
    }

    /// A trailer that is heard right now, or about to be.
    pub fn is_loud(&self) -> bool {
        matches!(self.items.get(self.at), Some(Item::Trailer { .. })) && !self.video.as_ref().is_some_and(|v| matches!(v.state(), State::Failed | State::Ended))
    }

    pub fn show(&mut self, ctx: &Context, model: &Model, shown: f32) -> Outcome {
        let screen = ctx.content_rect();
        if ctx.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_pressed()) {
            self.touched = Instant::now();
        }
        let area = egui::Area::new(Id::new("modal")).order(Order::Foreground).fixed_pos(screen.min).constrain(false);
        area.show(ctx, |ui| {
            ui.set_opacity(shown);
            let all = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(screen, 0.0, Color32::BLACK);
            if all.clicked() {
                self.toggle();
            }
            let Some(item) = self.items.get(self.at).cloned() else { return Outcome::Close };
            let id = ui.id().with(self.at);
            ui.scope_builder(egui::UiBuilder::new().id(id).max_rect(screen), |ui| {
                appear(ui, self.turned.0, 0.25);
                match &item {
                    Item::Trailer { picture, stream, .. } => self.trailer(ui, model, screen, picture, stream),
                    Item::Screenshot { small, full } => self.screenshot(ui, model, screen, small, full),
                }
            });
            self.controls(ui, model, screen, &item)
        })
        .inner
    }

    fn screenshot(&self, ui: &mut Ui, model: &Model, screen: Rect, small: &str, full: &str) {
        let wanted = (screen.width() * ui.ctx().pixels_per_point()).min(2560.0) as u32;
        match self.covers.wide(ui.ctx(), model, full, wanted).or_else(|| self.covers.wide(ui.ctx(), model, small, super::details::SMALL)) {
            Some((texture, size)) => picture(ui.painter(), texture, size, screen, 0.0, false, 1.0, Color32::WHITE),
            None => spinner(ui.painter(), screen.center(), 24.0, theme::TEXT),
        }
        // The next one is ready by the time it is wanted.
        if let Some(Item::Screenshot { full, .. }) = self.items.get(self.at + 1) {
            self.covers.wide(ui.ctx(), model, full, wanted);
        }
    }

    fn trailer(&mut self, ui: &mut Ui, model: &Model, screen: Rect, still: &str, stream: &str) {
        let video = self.video.get_or_insert_with(|| {
            let handle = model.ui.clone();
            Video::open(stream, move || handle.post(|_| {})) // draws a new frame
        });
        if let Some(frame) = video.take_frame() {
            match &mut self.frame {
                Some(texture) => texture.set(frame, TextureOptions::LINEAR),
                None => self.frame = Some(ui.ctx().load_texture("trailer", frame, TextureOptions::LINEAR)),
            }
        }
        let still = self.covers.wide(ui.ctx(), model, still, super::details::SMALL);
        match self.frame.as_ref().map(|f| (f.id(), f.size_vec2())).or(still) {
            Some((texture, size)) => picture(ui.painter(), texture, size, screen, 0.0, false, 1.0, Color32::WHITE),
            None => {}
        }
        match video.state() {
            State::Loading => spinner(ui.painter(), screen.center(), 26.0, theme::TEXT),
            State::Failed => {
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(0xA0));
                ui.painter().text(screen.center(), Align2::CENTER_CENTER, "This trailer couldn't be played. Check your connection.", fonts::semibold(20.0), theme::TEXT);
            }
            _ => {}
        }
    }

    fn controls(&mut self, ui: &mut Ui, model: &Model, screen: Rect, item: &Item) -> Outcome {
        let paused = self.video.as_ref().is_some_and(|v| v.state() == State::Paused);
        let awake = self.touched.elapsed() < REST || paused;
        let t = ui.ctx().animate_bool_with_time(ui.id().with("controls"), awake, 0.25);
        ui.ctx().request_repaint_after(Duration::from_millis(250));
        if t <= 0.0 {
            ui.ctx().set_cursor_icon(CursorIcon::None);
            return Outcome::Keep;
        }
        ui.multiply_opacity(t);
        let bottom = Rect::from_min_max(pos2(screen.left(), screen.bottom() - 180.0), screen.max);
        ui.painter().add(vertical_gradient(bottom, Color32::TRANSPARENT, Color32::from_black_alpha(0xD0)));
        let (left, right, y) = (screen.left() + 64.0, screen.right() - 64.0, screen.bottom() - 52.0);
        let painter = ui.painter().clone();

        let mut text_left = left;
        if let (Item::Trailer { .. }, Some(video)) = (item, &self.video) {
            let button = Rect::from_center_size(pos2(left + 26.0, y), Vec2::splat(52.0));
            let response = ui.interact(button, ui.id().with("play"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            play_button(&painter, &response, 26.0, video.state() == State::Playing, theme::TEXT, theme::BACKGROUND);
            if response.clicked() {
                video.toggle();
            }
            text_left += 76.0;
            if let Some((now, all)) = video.time() {
                let bar = Rect::from_min_max(pos2(left, y - 58.0), pos2(right, y - 38.0));
                let line = Rect::from_center_size(bar.center(), vec2(bar.width(), 5.0));
                painter.rect_filled(line, 2.5, Color32::from_white_alpha(0x50));
                let done = (now.as_secs_f32() / all.as_secs_f32()).min(1.0);
                painter.rect_filled(Rect::from_min_size(line.min, vec2(line.width() * done, 5.0)), 2.5, model.theme.accent);
                let response = ui.interact(bar, ui.id().with("seek"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                if let Some(at) = response.interact_pointer_pos().filter(|_| response.clicked()) {
                    video.seek(all.mul_f32(((at.x - line.left()) / line.width()).clamp(0.0, 1.0)));
                }
            }
        }
        let title = match item {
            Item::Trailer { title, .. } => title.as_str(),
            Item::Screenshot { .. } => "Screenshot",
        };
        text_elided(&painter, pos2(text_left, y - 9.0), Align2::LEFT_CENTER, title, fonts::semibold(19.0), theme::TEXT, screen.width() * 0.5);
        let count = format!("{} of {}", self.at + 1, self.items.len());
        painter.text(pos2(text_left, y + 14.0), Align2::LEFT_CENTER, count, fonts::regular(14.5), theme::TEXT_SOFT);

        let mut x = right;
        let mut hints = vec![(model.label(Action::Back), "Close"), ("◀▶", "Previous, next")];
        if matches!(item, Item::Trailer { .. }) {
            hints.insert(1, (model.label(Action::Confirm), if paused { "Play" } else { "Pause" }));
        }
        for (key, text) in hints {
            x = header::hint(&painter, pos2(x, y), key, text, 1.0) - 24.0;
        }

        let mut outcome = Outcome::Keep;
        for (forward, glyph, x) in [(false, "\u{E76B}", screen.left() + 52.0), (true, "\u{E76C}", screen.right() - 52.0)] {
            let possible = if forward { self.at + 1 < self.items.len() } else { self.at > 0 };
            if possible {
                let nudge = 8.0 * skip_nudge(ui.ctx(), Some(self.turned), forward);
                let button = Rect::from_center_size(pos2(x + nudge, screen.center().y), Vec2::splat(56.0));
                painter.circle_filled(button.center(), 28.0, Color32::from_black_alpha(0x90));
                if glyph_button(ui, if forward { "next" } else { "previous" }, button, glyph, 18.0, theme::TEXT, None).clicked() {
                    self.turn(forward);
                }
            }
        }
        let close = Rect::from_center_size(pos2(screen.right() - 52.0, screen.top() + 52.0), Vec2::splat(48.0));
        painter.circle_filled(close.center(), 24.0, Color32::from_black_alpha(0x90));
        if glyph_button(ui, "close", close, "\u{E711}", 15.0, theme::TEXT, None).on_hover_text("Close").clicked() {
            outcome = Outcome::Close;
        }
        outcome
    }
}
