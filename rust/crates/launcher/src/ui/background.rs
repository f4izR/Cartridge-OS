//! The selected game's artwork behind the Home screen.

use super::widgets::{picture, vertical_gradient};
use crate::model::Model;
use crate::services::animated::{may_be_animated, Player};
use crate::services::artwork_cache;
use egui::{Color32, Rect, TextureHandle, TextureOptions, Ui};
use std::time::{Duration, Instant};

/// Holding a direction shouldn't decode every picture it passes.
const DEBOUNCE: Duration = Duration::from_millis(120);
const FADE: f32 = 0.25;
const SCRIM: Color32 = Color32::from_rgb(0x0E, 0x14, 0x20);

#[derive(Clone, PartialEq)]
struct Source {
    game: i64,
    path: Option<String>,
    /// A wide picture is shown whole over a blurred copy of itself; box art fills the screen.
    landscape: bool,
}

#[derive(Default)]
pub struct Background {
    wanted: Option<Source>,
    wanted_since: Option<Instant>,
    requested: bool,
    landscape: bool,
    sharp: Option<TextureHandle>,
    blurred: Option<TextureHandle>,
    player: Option<Player>,
    shown_at: Option<Instant>,
}

impl Background {
    pub fn show(&mut self, ui: &Ui, rect: Rect, model: &mut Model) {
        let now = Instant::now();
        self.follow_selection(ui, model, now);
        if let Some(player) = &mut self.player {
            if let Some(frame) = player.poll(now) {
                match &mut self.sharp {
                    Some(texture) => texture.set(frame, TextureOptions::LINEAR),
                    None => self.sharp = Some(ui.ctx().load_texture("background", frame, TextureOptions::LINEAR)),
                }
            }
            match player.wait(now) {
                Some(wait) => ui.ctx().request_repaint_after(wait),
                None => self.player = None,
            }
        }

        let alpha = self.shown_at.map_or(1.0, |at| (at.elapsed().as_secs_f32() / FADE).min(1.0));
        if alpha < 1.0 {
            ui.ctx().request_repaint();
        }
        let tint = Color32::WHITE.gamma_multiply(alpha);
        let painter = ui.painter();
        for (texture, cover) in [(&self.blurred, true), (&self.sharp, !self.landscape)] {
            if let Some(texture) = texture {
                picture(painter, texture.id(), texture.size_vec2(), rect, 0.0, cover, 1.0, tint);
            }
        }
        // Darkens the bottom for the text and carousel, and the top for the header.
        let at = |t: f32| rect.top() + rect.height() * t;
        let band = |from, to| Rect::from_x_y_ranges(rect.x_range(), at(from)..=at(to));
        painter.add(vertical_gradient(band(0.25, 1.0), Color32::TRANSPARENT, SCRIM.gamma_multiply(0.94)));
        painter.add(vertical_gradient(band(0.0, 0.18), SCRIM.gamma_multiply(0.69), Color32::TRANSPARENT));
    }

    fn follow_selection(&mut self, ui: &Ui, model: &mut Model, now: Instant) {
        let source = model.library.selected().map(|tile| {
            let landscape = tile.landscape();
            Source {
                game: tile.game.id,
                path: landscape.map(str::to_owned).or_else(|| tile.game.artwork_path.clone()),
                landscape: landscape.is_some(),
            }
        });
        if source != self.wanted {
            self.wanted = source;
            self.wanted_since = Some(now);
            self.requested = false;
        }
        if self.requested {
            return;
        }
        let waited = self.wanted_since.map_or(DEBOUNCE, |at| now - at);
        if waited < DEBOUNCE {
            ui.ctx().request_repaint_after(DEBOUNCE - waited);
            return;
        }
        self.requested = true;
        let Some(source) = self.wanted.clone() else {
            return self.clear();
        };
        model.fetch_missing_hero(source.game);
        let Some(path) = source.path.clone() else {
            return self.clear();
        };
        let ui = model.ui.clone();
        model.decoding.run(move || {
            let sharp = artwork_cache::load(path.as_ref(), artwork_cache::FULLSCREEN_WIDTH);
            let blurred = source.landscape.then(|| artwork_cache::load_blurred(path.as_ref())).flatten();
            ui.post(move |app| {
                let Some((ctx, state)) = app.launcher_ui() else { return };
                let background = &mut state.background;
                if background.wanted.as_ref() != Some(&source) {
                    return; // the selection moved on
                }
                let mut texture = |image| ctx.load_texture("background", image, TextureOptions::LINEAR);
                background.sharp = sharp.map(&mut texture);
                background.blurred = blurred.map(&mut texture);
                background.landscape = source.landscape;
                background.player = Some(path).filter(|p| may_be_animated(p.as_ref())).map(|p| Player::open(p.into()));
                background.shown_at = Some(Instant::now());
            });
        });
    }

    fn clear(&mut self) {
        self.sharp = None;
        self.blurred = None;
        self.player = None;
    }
}
