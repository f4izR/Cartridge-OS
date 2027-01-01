//! The page about one game, under its tile on Home: what it is, how far the user got, what its developer
//! announced, and its trailers and screenshots.

use super::covers::Covers;
use super::modals::Modal;
use super::reader::{achievement_icon, day, described, Content, Reader};
use super::viewer::{self, Viewer};
use super::widgets::{appear, drawable, elided, picture, spinner, text_elided, ButtonStyle, Kit};
use super::{fonts, Cmd, Layout, State};
use crate::model::Model;
use crate::services::theme;
use cartridge_core::game_info::{self, GameInfo, News};
use cartridge_core::steam_stats::{self, Achievement};
use egui::{pos2, vec2, Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::time::{Duration, Instant};

/// Pixels across of the pictures on the page.
pub const SMALL: u32 = 600;
const REFRESH: Duration = Duration::from_secs(5 * 60);
const RADIUS: f32 = 16.0;
const GAP: f32 = 20.0;
/// The focus ring sticks out this far.
const BLEED: f32 = 12.0;
const MAX_NEWS: usize = 3;

pub struct Details {
    pub id: i64,
    /// `None` until something was found out, and inside if that was nothing.
    info: Option<Option<GameInfo>>,
    news: Vec<News>,
    asked_for_news: Option<Instant>,
    achievements: Option<Vec<Achievement>>,
    covers: Covers,
    arrived: Instant,
    /// What the right stick still wants to scroll by.
    push: f32,
}

impl Details {
    pub fn push(&mut self, y: f32) {
        self.push += y * 30.0;
    }

    pub fn open(model: &Model, id: i64) -> Self {
        if let Some(game) = model.library.get(id).map(|t| t.game.clone()) {
            let ui = model.ui.clone();
            model.background(move || {
                let info = game_info::look_up(&game);
                let steam_id = info.as_ref().and_then(|i| i.steam_id);
                let achievements = steam_id.and_then(steam_stats::achievements);
                ui.post(move |app| {
                    let Some(details) = app.launcher_ui().and_then(|(_, state)| state.details_of(id)) else { return };
                    details.info = Some(info);
                    details.achievements = achievements;
                    details.arrived = Instant::now();
                });
            });
        }
        Self { id, info: None, news: Vec::new(), asked_for_news: None, achievements: None, covers: Covers::default(), arrived: Instant::now(), push: 0.0 }
    }

    fn info(&self) -> Option<&GameInfo> {
        self.info.as_ref()?.as_ref()
    }

    /// Again every few minutes while the page is open, so it is always up to date.
    fn refresh_news(&mut self, ui: &Ui, model: &Model) {
        let Some(steam_id) = self.info().and_then(|i| i.steam_id) else { return };
        if self.asked_for_news.is_some_and(|at| at.elapsed() < REFRESH) {
            return ui.ctx().request_repaint_after(REFRESH);
        }
        self.asked_for_news = Some(Instant::now());
        let (handle, id) = (model.ui.clone(), self.id);
        model.background(move || {
            let Some(news) = game_info::news(steam_id) else { return };
            handle.post(move |app| {
                if let Some(details) = app.launcher_ui().and_then(|(_, state)| state.details_of(id)) {
                    details.news = news;
                }
            });
        });
    }

    pub fn show(&mut self, state: &mut State, ui: &mut Ui, model: &mut Model, layout: Layout, commands: &mut Vec<Cmd>) {
        let k = layout.text;
        self.refresh_news(ui, model);
        let area = layout.columns(layout.screen.top() + 104.0 * k, layout.hints_y() - 34.0 * k);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area.expand2(vec2(BLEED, 0.0))));
        egui::ScrollArea::vertical().id_salt(("details", self.id)).auto_shrink(false).show(&mut ui, |ui| {
            let by = std::mem::take(&mut self.push);
            if by != 0.0 {
                ui.scroll_with_delta(vec2(0.0, by));
            }
            let mut kit = Kit { nav: &mut state.nav, icons: &mut state.icons, theme: model.theme, text: 16.0 * k };
            let width = area.width();
            ui.spacing_mut().item_spacing = vec2(12.0 * k, 0.0);
            ui.add_space(BLEED);
            let mut open = None;
            self.top(ui, &mut kit, model, width, k, commands, &mut open);
            ui.add_space(36.0 * k);
            let page = ui.id().with("page");
            ui.scope_builder(egui::UiBuilder::new().id(page), |ui| {
                appear(ui, self.arrived, 0.35);
                self.progress_and_news(ui, &mut kit, model, width, k, &mut open);
                self.gallery(ui, &mut kit, model, width, k, &mut open);
                self.source(ui, k);
            });
            ui.add_space(30.0 * k);
            if open.is_some() {
                state.modal = open;
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn top(&mut self, ui: &mut Ui, kit: &mut Kit, model: &mut Model, width: f32, k: f32, commands: &mut Vec<Cmd>, open: &mut Option<Modal>) {
        let Some(tile) = model.library.get(self.id) else { return };
        let (title, running) = (tile.game.title.clone(), model.running_id == Some(self.id));
        let played = format!("{} played  ·  Last played {}", tile.playtime_label(), tile.last_played_label().to_lowercase());
        let has_media = self.info().is_some_and(|i| !i.trailers.is_empty() || !i.screenshots.is_empty());
        let media = if has_media { vec2(520.0, 292.5) * k } else { Vec2::ZERO };
        let text_width = width - media.x - if has_media { 64.0 * k } else { 0.0 };
        let start = ui.cursor().min + vec2(BLEED, 0.0);

        let painter = ui.painter().clone();
        let mut y = start.y;
        let line = |y: &mut f32, galley: std::sync::Arc<egui::Galley>, color, gap: f32| {
            let height = galley.size().y;
            painter.galley(pos2(start.x, *y), galley, color);
            *y += height + gap;
        };
        line(&mut y, elided(&painter, &title, fonts::bold(44.0 * k), Color32::WHITE, text_width, 2), Color32::WHITE, 6.0 * k);
        let mut facts: Vec<String> = Vec::new();
        if let Some(info) = self.info() {
            facts.extend(info.genres.iter().cloned());
            facts.extend(info.developer.iter().cloned());
            facts.extend(info.released.iter().cloned());
        }
        if !facts.is_empty() {
            line(&mut y, elided(&painter, &facts.join("  ·  "), fonts::semibold(16.0 * k), theme::TEXT_SOFT, text_width, 1), theme::TEXT_SOFT, 6.0 * k);
        }
        let status = if running { "Running now".to_owned() } else { played };
        let color = if running { theme::SUCCESS } else { theme::TEXT_SOFT };
        line(&mut y, elided(&painter, &status, fonts::regular(16.0 * k), color, text_width, 1), color, 18.0 * k);
        match &self.info {
            Some(Some(info)) => line(&mut y, elided(&painter, &info.about, fonts::regular(18.0 * k), theme::TEXT, text_width.min(980.0 * k), 6), theme::TEXT, 24.0 * k),
            Some(None) => line(&mut y, elided(&painter, "Nothing was found about this game online.", fonts::regular(17.0 * k), theme::TEXT_SOFT, text_width, 2), theme::TEXT_SOFT, 24.0 * k),
            None => {
                spinner(&painter, pos2(start.x + 14.0 * k, y + 14.0 * k), 11.0 * k, theme::TEXT);
                painter.text(pos2(start.x + 40.0 * k, y + 14.0 * k), Align2::LEFT_CENTER, "Looking this game up…", fonts::regular(17.0 * k), theme::TEXT_SOFT);
                y += 52.0 * k;
            }
        }

        let trailer = self.info().is_some_and(|i| !i.trailers.is_empty());
        let buttons = Rect::from_min_size(pos2(start.x, y), vec2(text_width, 48.0 * k));
        let mut row = ui.new_child(egui::UiBuilder::new().id_salt("buttons").max_rect(buttons).layout(egui::Layout::left_to_right(egui::Align::Min)));
        let play = if running { "Resume" } else { "Play" };
        kit.nav.prefer(row.id().with(("button", play)));
        if kit.button_sized(&mut row, play, ButtonStyle::Primary, Some(150.0 * k), true) {
            model.library.select(self.id);
            commands.push(Cmd::LaunchSelected);
        }
        if running && kit.button(&mut row, "Close Game", ButtonStyle::Solid(theme::ERROR)) {
            commands.push(Cmd::QuitGame);
        }
        if trailer && kit.button(&mut row, "Watch Trailer", ButtonStyle::Secondary) {
            *open = self.viewer(0);
        }
        let mut bottom = buttons.bottom();

        if let Some(first) = self.info().map(viewer::items).and_then(|items| items.into_iter().next()) {
            let place = Rect::from_min_size(pos2(start.x + width - media.x, start.y + 6.0 * k), media);
            if self.thumbnail(ui, kit, model, &first, place, k) {
                *open = self.viewer(0);
            }
            bottom = bottom.max(place.bottom());
        }
        ui.allocate_space(vec2(width, bottom - start.y));
    }

    fn viewer(&self, at: usize) -> Option<Modal> {
        Some(Modal::Viewer(Box::new(Viewer::new(viewer::items(self.info()?), at, self.covers.clone()))))
    }

    /// One picture of the gallery, with a play sign on trailers.
    fn thumbnail(&self, ui: &mut Ui, kit: &mut Kit, model: &Model, item: &viewer::Item, rect: Rect, k: f32) -> bool {
        let (url, trailer) = match item {
            viewer::Item::Trailer { picture, .. } => (picture, true),
            viewer::Item::Screenshot { small, .. } => (small, false),
        };
        let radius = 12.0 * k;
        let id = ui.id().with(("picture", url));
        let (response, clicked) = kit.interact(ui, id, rect, radius);
        let lit = ui.ctx().animate_bool_with_time(id.with("lit"), response.hovered() || kit.nav.shows_focus(id), 0.16);
        // Off the screen it doesn't have to be loaded yet.
        if !ui.is_rect_visible(rect.expand(300.0)) {
            return clicked;
        }
        let painter = ui.painter();
        painter.rect_filled(rect, radius, theme::HOVER);
        if let Some((texture, size)) = self.covers.wide(ui.ctx(), model, url, SMALL) {
            picture(painter, texture, size, rect, radius, true, 1.0 + 0.05 * lit, Color32::WHITE);
        }
        if trailer {
            painter.rect_filled(rect, radius, Color32::from_black_alpha(0x40));
            let size = (rect.height() * 0.13).clamp(18.0, 40.0) * (1.0 + 0.1 * lit);
            painter.circle_filled(rect.center(), size, Color32::from_black_alpha(0xA0));
            let arrow = [vec2(-0.32, -0.45), vec2(0.5, 0.0), vec2(-0.32, 0.45)].map(|v| rect.center() + v * size);
            painter.add(egui::Shape::convex_polygon(arrow.to_vec(), theme::TEXT, Stroke::NONE));
        }
        painter.rect_stroke(rect, radius, Stroke::new(1.0_f32, theme::HAIRLINE), StrokeKind::Inside);
        clicked
    }

    fn progress_and_news(&mut self, ui: &mut Ui, kit: &mut Kit, model: &Model, width: f32, k: f32, open: &mut Option<Modal>) {
        let news = self.news.len().min(MAX_NEWS);
        let achievements = self.achievements.as_deref().unwrap_or_default();
        if news == 0 && achievements.is_empty() {
            return;
        }
        let gap = GAP * k;
        let height = 332.0 * k;
        let (row, _) = ui.allocate_exact_size(vec2(width + BLEED, height + 48.0 * k), Sense::hover());
        let origin = row.min + vec2(BLEED, 48.0 * k);
        let heading = |ui: &Ui, x: f32, text: &str| {
            ui.painter().text(pos2(x, row.top() + 16.0 * k), Align2::LEFT_CENTER, text, fonts::semibold(22.0 * k), theme::TEXT);
        };
        let left_width = match (achievements.is_empty(), news) {
            (true, _) => 0.0,
            (false, 0) => width,
            _ => (width - gap) * 0.4,
        };
        if !achievements.is_empty() {
            heading(ui, origin.x, "Achievements");
            let rect = Rect::from_min_size(origin, vec2(left_width, height));
            if self.achievement_card(ui, kit, model, achievements, rect, k) {
                let got = achievements.iter().filter(|a| a.unlocked.is_some()).count();
                let note = format!("{got} of {} unlocked", achievements.len());
                *open = Some(Modal::Reader(Reader::new("Achievements", note, Content::Achievements(achievements.to_vec(), self.covers.clone()))));
            }
        }
        if news > 0 {
            let x = origin.x + if left_width > 0.0 { left_width + gap } else { 0.0 };
            heading(ui, x, "Latest Updates");
            let wide = origin.x + width - x;
            let each = (height - 2.0 * 12.0 * k) / MAX_NEWS as f32;
            for (i, news) in self.news.iter().take(news).enumerate() {
                let rect = Rect::from_min_size(pos2(x, origin.y + i as f32 * (each + 12.0 * k)), vec2(wide, each));
                if news_card(ui, kit, news, i, rect, k) {
                    let text = if news.text.is_empty() { "This post has no text.".to_owned() } else { news.text.clone() };
                    *open = Some(Modal::Reader(Reader::new(&news.title, day(news.date), Content::Text(text))));
                }
            }
        }
        ui.add_space(32.0 * k);
    }

    fn achievement_card(&self, ui: &mut Ui, kit: &mut Kit, model: &Model, list: &[Achievement], rect: Rect, k: f32) -> bool {
        let clicked = card(ui, kit, "achievements", rect, k);
        let got = list.iter().filter(|a| a.unlocked.is_some()).count();
        let inner = rect.shrink2(vec2(24.0, 22.0) * k);
        let painter = ui.painter();
        painter.text(inner.left_top(), Align2::LEFT_TOP, format!("{got}"), fonts::bold(34.0 * k), theme::TEXT);
        painter.text(inner.right_top() + vec2(0.0, 12.0 * k), Align2::RIGHT_TOP, format!("of {}  ·  {}%", list.len(), got * 100 / list.len().max(1)), fonts::regular(16.0 * k), theme::TEXT_SOFT);
        let bar = Rect::from_min_size(inner.left_top() + vec2(0.0, 54.0 * k), vec2(inner.width(), 8.0 * k));
        painter.rect_filled(bar, bar.height() / 2.0, theme::PILL);
        // Fills up as the page opens.
        let t = super::widgets::ease_out_cubic((self.arrived.elapsed().as_secs_f32() - 0.2) / 0.9);
        let part = got as f32 / list.len().max(1) as f32 * t;
        if part > 0.0 {
            painter.rect_filled(Rect::from_min_size(bar.min, vec2((bar.width() * part).max(bar.height()), bar.height())), bar.height() / 2.0, model.theme.accent);
        }
        if t < 1.0 {
            ui.ctx().request_repaint();
        }
        for (i, achievement) in list.iter().take(3).enumerate() {
            let y = bar.bottom() + (48.0 + 70.0 * i as f32) * k;
            let icon = Rect::from_center_size(pos2(inner.left() + 26.0 * k, y), Vec2::splat(52.0 * k));
            achievement_icon(ui, model, &self.covers, achievement, icon, 10.0 * k);
            let (name, about) = described(achievement);
            let left = icon.right() + 16.0 * k;
            let width = inner.right() - left;
            text_elided(ui.painter(), pos2(left, y - 11.0 * k), Align2::LEFT_CENTER, name, fonts::semibold(16.0 * k), theme::TEXT, width);
            text_elided(ui.painter(), pos2(left, y + 12.0 * k), Align2::LEFT_CENTER, about, fonts::regular(14.0 * k), theme::TEXT_SOFT, width);
        }
        clicked
    }

    fn gallery(&mut self, ui: &mut Ui, kit: &mut Kit, model: &Model, width: f32, k: f32, open: &mut Option<Modal>) {
        // The first one is at the top of the page already.
        let items = self.info().map(viewer::items).unwrap_or_default();
        if items.len() < 2 {
            return;
        }
        let (gap, columns) = (GAP * k, if width >= 1200.0 { 4 } else { 3 });
        let cell = (width - gap * (columns - 1) as f32) / columns as f32;
        let size = vec2(cell, cell * 9.0 / 16.0);
        let rows = (items.len() - 1).div_ceil(columns);
        let (all, _) = ui.allocate_exact_size(vec2(width + BLEED, 48.0 * k + rows as f32 * (size.y + gap)), Sense::hover());
        ui.painter().text(pos2(all.left() + BLEED, all.top() + 16.0 * k), Align2::LEFT_CENTER, "Trailers and Screenshots", fonts::semibold(22.0 * k), theme::TEXT);
        for (i, item) in items.iter().enumerate().skip(1) {
            let (row, column) = ((i - 1) / columns, (i - 1) % columns);
            let corner = all.min + vec2(BLEED + column as f32 * (cell + gap), 48.0 * k + row as f32 * (size.y + gap));
            if self.thumbnail(ui, kit, model, item, Rect::from_min_size(corner, size), k) {
                *open = self.viewer(i);
            }
        }
    }

    fn source(&self, ui: &mut Ui, k: f32) {
        let Some(info) = self.info() else { return };
        let text = match info.steam_id {
            Some(_) => "Game information, pictures and updates from Steam.",
            None => "Description from Wikipedia, under CC BY-SA 4.0.",
        };
        ui.horizontal(|ui| {
            ui.add_space(BLEED);
            ui.label(egui::RichText::new(text).font(fonts::regular(13.5 * k)).color(theme::TEXT_MUTED));
        });
    }
}

fn card(ui: &Ui, kit: &mut Kit, salt: impl std::hash::Hash, rect: Rect, k: f32) -> bool {
    let id = ui.id().with(salt);
    let (response, clicked) = kit.interact(ui, id, rect, RADIUS * k);
    let lit = ui.ctx().animate_bool_with_time(id.with("lit"), response.hovered() || kit.nav.shows_focus(id), 0.14);
    let painter = ui.painter();
    painter.rect(rect, RADIUS * k, theme::CARD, Stroke::new(1.0_f32, theme::HAIRLINE), StrokeKind::Inside);
    painter.rect_filled(rect, RADIUS * k, theme::HAIRLINE.gamma_multiply(lit));
    clicked
}

fn news_card(ui: &mut Ui, kit: &mut Kit, news: &News, i: usize, rect: Rect, k: f32) -> bool {
    let clicked = card(ui, kit, ("news", i), rect, k);
    let inner = rect.shrink2(vec2(22.0, 16.0) * k);
    let painter = ui.painter();
    painter.text(pos2(inner.right(), inner.top() + 10.0 * k), Align2::RIGHT_CENTER, day(news.date), fonts::regular(14.0 * k), theme::TEXT_SOFT);
    text_elided(painter, pos2(inner.left(), inner.top() + 10.0 * k), Align2::LEFT_CENTER, &news.title, fonts::semibold(17.0 * k), theme::TEXT, inner.width() - 120.0 * k);
    // The first lines, run together.
    let start: String = news.text.split_whitespace().take(60).collect::<Vec<_>>().join(" ");
    let text = elided(painter, &drawable(&start), fonts::regular(14.5 * k), theme::TEXT_SOFT, inner.width(), 2);
    painter.galley(pos2(inner.left(), inner.top() + 26.0 * k), text, theme::TEXT_SOFT);
    clicked
}
