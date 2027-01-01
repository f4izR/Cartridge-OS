//! The screen saver: the games' own artwork drifting behind a large clock, with the last games played and
//! the music underneath. Everything it shows is already on the PC for the other screens.

use super::background::{pan, ZOOM};
use super::home::{cover_or_icon, tile_art};
use super::widgets::{cover_uv, gradient_polygon, text_elided, vertical_gradient};
use super::{fonts, music};
use crate::model::{Library, Model};
use crate::services::artwork_cache::{self, TILE_WIDTH};
use crate::services::theme;
use egui::{pos2, vec2, Align2, Color32, ColorImage, Context, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2};
use std::time::{Duration, Instant};

const EACH_IMAGE: Duration = Duration::from_secs(12);
const CROSSFADE: f32 = 2.0;
const FADE_OUT: f32 = 0.25;
const RECENT: usize = 3;

#[derive(Debug, Clone, PartialEq)]
struct Scene {
    title: String,
    path: String,
    /// No wide picture, so the portrait cover is blurred into a colour backdrop, like on Home.
    soft: bool,
}

struct Backdrop {
    texture: TextureHandle,
    title: String,
    since: Instant,
    until: Instant,
}

pub struct Saver {
    /// The last one shown.
    at: Option<Scene>,
    /// Pictures that wouldn't open.
    broken: Vec<String>,
    /// Games whose missing wide picture hasn't been looked for yet.
    to_fetch: Vec<i64>,
    current: Option<Backdrop>,
    previous: Option<Backdrop>,
    loading: bool,
    /// The last games played and their covers.
    recent: Vec<(i64, Option<TextureHandle>)>,
    asked_for_covers: bool,
    cover: Option<(u64, Option<TextureHandle>)>,
    icon: Option<(String, Option<TextureHandle>)>,
    started: Instant,
    leaving: Option<Instant>,
}

/// Every game with a wide picture: the last ones played first, then the rest of the library. Covers stand
/// in only while no game has one.
fn scenes(library: &Library) -> Vec<Scene> {
    let others = library.games.iter().map(|t| t.game.id).filter(|id| !library.recent.contains(id));
    let games = library.recent.iter().copied().chain(others).filter_map(|id| library.get(id));
    let mut scenes: Vec<Scene> = games
        .filter_map(|tile| {
            let wide = tile.landscape();
            let path = wide.map(str::to_owned).or_else(|| tile.game.artwork_path.clone())?;
            Some(Scene { title: tile.game.title.clone(), path, soft: wide.is_none() })
        })
        .collect();
    if scenes.iter().any(|s| !s.soft) {
        scenes.retain(|s| !s.soft);
    }
    scenes
}

/// The one after `last`, going round. Starts over when that one is gone.
fn after<'a>(scenes: &'a [Scene], last: Option<&Scene>) -> Option<&'a Scene> {
    let next = last.and_then(|last| scenes.iter().position(|s| s == last)).map_or(0, |i| i + 1);
    scenes.get(next).or(scenes.first())
}

impl Saver {
    pub fn new(library: &Library) -> Self {
        Self {
            at: None,
            broken: Vec::new(),
            to_fetch: library.games.iter().rev().filter(|t| t.landscape().is_none()).map(|t| t.game.id).collect(),
            current: None,
            previous: None,
            loading: false,
            recent: library.recent.iter().take(RECENT).map(|&id| (id, None)).collect(),
            asked_for_covers: false,
            cover: None,
            icon: None,
            started: Instant::now(),
            leaving: None,
        }
    }

    pub fn leave(&mut self) {
        self.leaving.get_or_insert_with(Instant::now);
    }

    /// True once it has faded out.
    pub fn show(&mut self, ctx: &Context, model: &mut Model) -> bool {
        ctx.set_cursor_icon(egui::CursorIcon::None);
        let screen = ctx.content_rect();
        self.load_next(ctx, screen, model);
        self.load_covers(model);

        let painter = ctx.layer_painter(egui::LayerId::background());
        painter.rect_filled(screen, 0.0, Color32::BLACK);
        let t = self.current.as_ref().map_or(1.0, |b| (b.since.elapsed().as_secs_f32() / CROSSFADE).min(1.0));
        let eased = 0.5 - 0.5 * (t * std::f32::consts::PI).cos();
        if t >= 1.0 {
            self.previous = None;
        }
        for (backdrop, alpha) in [(&self.previous, 1.0), (&self.current, eased)] {
            if let Some(backdrop) = backdrop {
                let uv = pan(cover_uv(backdrop.texture.size_vec2(), screen.size(), ZOOM), backdrop.since.elapsed().as_secs_f32());
                painter.image(backdrop.texture.id(), screen, uv, Color32::WHITE.gamma_multiply(alpha));
            }
        }
        painter.rect_filled(screen, 0.0, Color32::from_black_alpha(0x38));
        vignette(&painter, screen);
        let lower = Rect::from_min_max(pos2(screen.left(), screen.center().y), screen.max);
        painter.add(vertical_gradient(lower, Color32::TRANSPARENT, Color32::from_black_alpha(0x90)));

        // Everything wanders a little, so that nothing burns into the screen.
        let k = (screen.height() / 1080.0).min(screen.width() / 1700.0).max(0.4);
        let minutes = self.started.elapsed().as_secs_f32() / 60.0;
        let centre = screen.center() + vec2((minutes * 0.9).sin() * 14.0, (minutes * 0.7).sin() * 10.0) * k;

        let now = chrono::Local::now();
        shadowed(&painter, centre - vec2(0.0, 110.0 * k), &now.format("%-I:%M %p").to_string(), fonts::light(150.0 * k), 1.0);
        shadowed(&painter, centre + vec2(0.0, 2.0 * k), &now.format("%A, %-d %B").to_string(), fonts::semibold(28.0 * k), 0.85);
        self.cards(ctx, &painter, centre + vec2(0.0, 92.0 * k), k, model);
        for (backdrop, alpha) in [(&self.previous, 1.0 - eased), (&self.current, eased)] {
            if let Some(backdrop) = backdrop {
                let at = screen.right_bottom() - vec2(48.0, 40.0) * k;
                painter.text(at, Align2::RIGHT_BOTTOM, &backdrop.title, fonts::semibold(17.0 * k), theme::TEXT_SOFT.gamma_multiply(alpha));
            }
        }

        let gone = self.leaving.map_or(0.0, |at| at.elapsed().as_secs_f32() / FADE_OUT).min(1.0);
        painter.rect_filled(screen, 0.0, Color32::BLACK.gamma_multiply(gone));
        if t < 1.0 || self.leaving.is_some() {
            ctx.request_repaint();
        } else {
            // As often as Home moves its background.
            let wait = if self.current.is_some() { 33 } else { 500 };
            ctx.request_repaint_after(Duration::from_millis(wait));
        }
        gone >= 1.0
    }

    /// A row in the middle of the screen: the last games played, then what is playing.
    fn cards(&mut self, ctx: &Context, painter: &Painter, top: Pos2, k: f32, model: &Model) {
        const GAP: f32 = 16.0;
        const GAME: Vec2 = vec2(330.0, 104.0);
        const MUSIC: Vec2 = vec2(390.0, 104.0);
        let games: Vec<_> = self.recent.iter().filter_map(|(id, cover)| Some((model.library.get(*id)?, cover))).collect();
        let playing = model.now_playing.as_ref();
        let parts = games.len() + playing.is_some() as usize;
        let width = games.len() as f32 * GAME.x + playing.map_or(0.0, |_| MUSIC.x) + parts.saturating_sub(1) as f32 * GAP;
        let mut left = top.x - width * k / 2.0;
        if !games.is_empty() {
            let at = pos2(left + 2.0 * k, top.y - 10.0 * k);
            painter.text(at, Align2::LEFT_BOTTOM, "Recently played", fonts::semibold(16.0 * k), theme::TEXT_SOFT);
        }
        for (tile, cover) in games {
            let rect = Rect::from_min_size(pos2(left, top.y), GAME * k);
            left = rect.right() + GAP * k;
            let text = card(painter, rect, k);
            let art = Rect::from_min_size(rect.min + Vec2::splat(12.0 * k), vec2(80.0 * k / 1.5, 80.0 * k));
            tile_art(painter, cover.as_ref().map(|c| (c.id(), c.size_vec2())), "", art, 6.0 * k, 12.0 * k, 1.0);
            let detail = format!("{} · {}", tile.last_played_label(), tile.playtime_label());
            lines(painter, art.right() + 14.0 * k, text, k, rect.top(), &tile.game.title, &detail);
        }
        if let Some(playing) = playing {
            let rect = Rect::from_min_size(pos2(left, top.y), MUSIC * k);
            let label = if playing.playing { "Now playing" } else { "Paused" };
            painter.text(pos2(left + 2.0 * k, top.y - 10.0 * k), Align2::LEFT_BOTTOM, label, fonts::semibold(16.0 * k), theme::TEXT_SOFT);
            let mut text = card(painter, rect, k);
            let load = |name: &str, image: &Option<ColorImage>| {
                image.clone().map(|image| ctx.load_texture(name, image, TextureOptions::LINEAR))
            };
            let (version, cover) = &model.now_playing_cover;
            if self.cover.as_ref().map(|(v, _)| v) != Some(version) {
                self.cover = Some((*version, load("saver cover", cover)));
            }
            if self.icon.as_ref().map(|(app, _)| app) != Some(&playing.app) {
                self.icon = Some((playing.app.clone(), load("saver icon", &model.now_playing_icon)));
            }
            let id = |texture: Option<&TextureHandle>| texture.map(TextureHandle::id);
            let cover = id(self.cover.as_ref().and_then(|(_, t)| t.as_ref()));
            let icon = id(self.icon.as_ref().and_then(|(_, t)| t.as_ref()));
            let art = Rect::from_min_size(rect.min + Vec2::splat(12.0 * k), Vec2::splat(80.0 * k));
            cover_or_icon(painter, cover, icon, playing.is_spotify(), art, 8.0 * k);
            if playing.is_spotify() {
                music::spotify_mark(painter, pos2(rect.right() - 24.0 * k, rect.top() + 24.0 * k), 8.0 * k);
                text -= 24.0 * k;
            }
            lines(painter, art.right() + 14.0 * k, text, k, rect.top(), &playing.title, &playing.artist);
        }
    }

    fn load_next(&mut self, ctx: &Context, screen: Rect, model: &mut Model) {
        let due = self.current.as_ref().is_none_or(|b| Instant::now() >= b.until);
        if !due || self.loading {
            return;
        }
        // One at a time, so a large library doesn't ask for everything at once.
        if let Some(id) = self.to_fetch.pop() {
            model.fetch_missing_hero(id);
        }
        // Looked up each time, so pictures that have just arrived take part.
        let mut scenes = scenes(&model.library);
        scenes.retain(|s| !self.broken.contains(&s.path));
        let Some(scene) = after(&scenes, self.at.as_ref()).cloned() else { return };
        if self.at.as_ref() == Some(&scene) {
            if let Some(current) = &mut self.current {
                current.until = Instant::now() + EACH_IMAGE; // the only one: it stays
            }
            return;
        }
        self.at = Some(scene.clone());
        self.loading = true;
        // The size Home uses on this monitor, so its cached copy is used again.
        let size = (screen.size() * ctx.pixels_per_point() * ZOOM).ceil();
        let (width, height) = (size.x.max(1.0) as u32, size.y.max(1.0) as u32);
        let ui = model.ui.clone();
        model.decoding.run(move || {
            let path = scene.path.as_ref();
            let image = if scene.soft { artwork_cache::load_blurred(path) } else { artwork_cache::load_covering(path, width, height) };
            ui.post(move |app| {
                let Some((ctx, saver)) = app.saver_ui() else { return };
                saver.loading = false;
                match image {
                    Some(image) => {
                        let texture = ctx.load_texture("saver", image, TextureOptions::LINEAR);
                        saver.previous = saver.current.replace(Backdrop { texture, title: scene.title, since: Instant::now(), until: Instant::now() + EACH_IMAGE });
                    }
                    // Unreadable: skip it, so broken files can't spin forever.
                    None => saver.broken.push(scene.path),
                }
            });
        });
    }

    fn load_covers(&mut self, model: &Model) {
        if std::mem::replace(&mut self.asked_for_covers, true) {
            return;
        }
        for &(id, _) in &self.recent {
            let Some(path) = model.library.get(id).and_then(|t| t.game.artwork_path.clone()) else { continue };
            let ui = model.ui.clone();
            model.decoding.run(move || {
                let Some(image) = artwork_cache::load(path.as_ref(), TILE_WIDTH) else { return };
                ui.post(move |app| {
                    let Some((ctx, saver)) = app.saver_ui() else { return };
                    let options = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
                    if let Some((_, cover)) = saver.recent.iter_mut().find(|(other, _)| *other == id) {
                        *cover = Some(ctx.load_texture("saver tile", image, options));
                    }
                });
            });
        }
    }
}

/// A see-through card. Returns where its text has to end.
fn card(painter: &Painter, rect: Rect, k: f32) -> f32 {
    painter.rect(rect, 16.0 * k, theme::GLASS.gamma_multiply(0.8), Stroke::new(1.0_f32, theme::HAIRLINE), StrokeKind::Inside);
    rect.right() - 16.0 * k
}

/// A title with a quieter line under it, halfway down the card whose text ends at `right`.
fn lines(painter: &Painter, left: f32, right: f32, k: f32, top: f32, title: &str, detail: &str) {
    text_elided(painter, pos2(left, top + 40.0 * k), Align2::LEFT_CENTER, title, fonts::semibold(18.0 * k), theme::TEXT, right - left);
    text_elided(painter, pos2(left, top + 66.0 * k), Align2::LEFT_CENTER, detail, fonts::regular(15.0 * k), theme::TEXT_SOFT, right - left);
}

fn shadowed(painter: &Painter, at: Pos2, text: &str, font: FontId, alpha: f32) {
    let offsets = [(3.0, 0.0), (-3.0, 0.0), (0.0, 3.0), (0.0, -3.0), (2.0, 2.0), (-2.0, 2.0), (2.0, -2.0), (-2.0, -2.0), (0.0, 6.0)];
    for (x, y) in offsets {
        painter.text(at + vec2(x, y), Align2::CENTER_CENTER, text, font.clone(), Color32::from_black_alpha(26));
    }
    painter.text(at, Align2::CENTER_CENTER, text, font, Color32::WHITE.gamma_multiply(alpha));
}

/// Darkens the corners: a ring of quads from the ellipse's edge outwards.
fn vignette(painter: &Painter, screen: Rect) {
    const STEPS: usize = 48;
    let radius = screen.size() * 0.9;
    let at = |i: usize, r: f32| -> Pos2 {
        let angle = std::f32::consts::TAU * i as f32 / STEPS as f32;
        screen.center() + Vec2::angled(angle) * radius * r
    };
    let dark = Color32::from_black_alpha(0x66);
    for i in 0..STEPS {
        let inner = [at(i, 0.55), at(i + 1, 0.55)];
        painter.add(gradient_polygon(&[inner[0], at(i, 1.0), at(i + 1, 1.0), inner[1]], |p| {
            if inner.contains(&p) { Color32::TRANSPARENT } else { dark }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Tile;
    use cartridge_core::Game;

    #[test]
    fn cycles_through_games_with_pictures_latest_first() {
        let game = |id: i64, cover: Option<&str>| {
            Tile::new(Game { id, artwork_path: cover.map(str::to_owned), ..Game::new(format!("Game {id}"), "game.exe") })
        };
        let mut library = Library {
            games: vec![game(1, Some("a.jpg")), game(2, None), game(3, Some("c.jpg"))],
            recent: vec![3, 2],
            ..Default::default()
        };
        let scenes = scenes(&library);
        assert_eq!(scenes.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Game 3", "Game 1"]);
        assert!(scenes.iter().all(|s| s.soft), "covers stand in for missing wide pictures");
        let titles: Vec<_> = [after(&scenes, None), after(&scenes, Some(&scenes[0])), after(&scenes, Some(&scenes[1]))]
            .map(|s| s.unwrap().title.clone())
            .into();
        assert_eq!(titles, ["Game 3", "Game 1", "Game 3"]);
        assert_eq!(after(&[], None), None);
        assert_eq!(Saver::new(&library).recent.len(), 2);

        // A game with a wide picture pushes the covers out.
        let wide = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        library.games[1].game.hero_image_path = Some(wide);
        assert_eq!(super::scenes(&library).iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Game 2"]);
    }
}
