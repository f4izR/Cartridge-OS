use super::fonts;
use super::icons::Icons;
use super::nav::Nav;
use crate::services::theme::{self, Theme};
use egui::epaint::{Mesh, RectShape, Shadow, Vertex};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Painter, Pos2, Rect, Response, Sense, Shape,
    Stroke, StrokeKind, TextureId, Ui, Vec2,
};
use std::time::Instant;

pub const UNIT: Rect = Rect { min: Pos2::ZERO, max: pos2(1.0, 1.0) };

/// What the widgets of a panel or dialog share.
pub struct Kit<'a> {
    pub nav: &'a mut Nav,
    pub icons: &'a mut Icons,
    pub theme: Theme,
    /// Font size of buttons, lists and text boxes.
    pub text: f32,
}

/// Room for a list of values at the right of a settings row.
const VALUE: f32 = 230.0;
const ROW_RADIUS: f32 = 14.0;

struct Row {
    value: Rect,
    clicked: bool,
    /// How far it has lit up under the focus or the mouse.
    lit: f32,
    /// Where a click landed.
    pointer: Option<Pos2>,
}

/// The option `step` further on, going round at both ends.
fn cycle(selected: Option<usize>, count: usize, step: isize) -> usize {
    match selected {
        Some(i) => (i as isize + step).rem_euclid(count as isize) as usize,
        None if step < 0 => count - 1,
        None => 0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ButtonStyle {
    /// Accent gradient.
    Primary,
    Secondary,
    /// Any solid colour with light text.
    Solid(Color32),
}

impl Kit<'_> {
    /// Mouse click or Confirm. Also registers with the focus system and draws the focus ring.
    pub fn interact(&mut self, ui: &Ui, id: Id, rect: Rect, radius: f32) -> (Response, bool) {
        let response = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        self.nav.item(ui, id, rect, false);
        if self.nav.shows_focus(id) {
            let ring = self.nav.ring(ui.ctx(), id, rect);
            focus_ring(ui.painter(), ring, radius, self.theme.accent);
        }
        let clicked = response.clicked() || self.nav.confirmed(id);
        if response.clicked() {
            self.nav.focus(id);
        }
        (response, clicked)
    }

    pub fn button(&mut self, ui: &mut Ui, text: &str, style: ButtonStyle) -> bool {
        self.button_sized(ui, text, style, None, true)
    }

    pub fn button_sized(&mut self, ui: &mut Ui, text: &str, style: ButtonStyle, width: Option<f32>, enabled: bool) -> bool {
        let color = match style {
            ButtonStyle::Primary => theme::ON_ACCENT,
            _ => theme::TEXT,
        };
        let galley = ui.painter().layout_no_wrap(text.into(), fonts::semibold(self.text), color);
        let size = vec2(width.unwrap_or(galley.size().x + 32.0), (galley.size().y + 18.0).max(self.text * 2.7).round());
        let id = ui.id().with(("button", text));
        let radius = size.y / 2.0;
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        if !enabled {
            let painter = ui.painter();
            painter.rect_filled(rect, radius, theme::HOVER);
            painter.text(rect.center(), Align2::CENTER_CENTER, text, fonts::semibold(self.text), theme::TEXT_MUTED);
            return false;
        }
        let (response, clicked) = self.interact(ui, id, rect, radius);
        match style {
            ButtonStyle::Primary => {
                let (from, to) = if response.is_pointer_button_down_on() {
                    (self.theme.accent_pressed, self.theme.accent_pressed)
                } else if response.hovered() {
                    (self.theme.accent_hover, self.theme.accent_hover)
                } else {
                    (self.theme.accent, self.theme.deep)
                };
                ui.painter().add(gradient_rect(rect, radius, from, to));
            }
            ButtonStyle::Secondary => {
                let fill = if response.hovered() { theme::BORDER } else { theme::HOVER };
                ui.painter().rect_filled(rect, radius, fill);
            }
            ButtonStyle::Solid(color) => {
                let fill = if response.hovered() { theme::mix(color, Color32::WHITE, 0.15) } else { color };
                ui.painter().rect_filled(rect, radius, fill);
            }
        }
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
        clicked
    }

    /// A settings row: a name, what it does, and room at the right for its value. The whole row is one button.
    #[allow(clippy::too_many_arguments)]
    fn row(&mut self, ui: &mut Ui, id: Id, title: &str, about: &str, value: f32, adjustable: bool, enabled: bool) -> Row {
        const PADDING: Vec2 = vec2(20.0, 14.0);
        let width = ui.available_width();
        let ink = if enabled { theme::TEXT } else { theme::TEXT_MUTED };
        let wrap = width - value - 2.0 * PADDING.x - 16.0;
        let title = elided(ui.painter(), title, fonts::semibold(16.0), ink, wrap, 1);
        let about = (!about.is_empty()).then(|| ui.painter().layout(about.into(), fonts::regular(14.0), theme::TEXT_SECONDARY, wrap));
        let text = title.size().y + about.as_ref().map_or(0.0, |a| a.size().y + 3.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, (text + 2.0 * PADDING.y).max(58.0).round()), Sense::hover());
        ui.add_space(8.0);
        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let response = ui.interact(rect, id, sense);
        if enabled {
            self.nav.item(ui, id, rect, adjustable);
        }
        let focused = self.nav.shows_focus(id);
        let lit = ui.ctx().animate_bool_with_time(id.with("lit"), enabled && (focused || response.hovered()), 0.14);
        let painter = ui.painter();
        painter.rect(rect, ROW_RADIUS, theme::CARD, Stroke::new(1.0_f32, theme::HAIRLINE), StrokeKind::Inside);
        painter.rect_filled(rect, ROW_RADIUS, theme::HAIRLINE.gamma_multiply(lit));
        if focused {
            let ring = self.nav.ring(ui.ctx(), id, rect);
            focus_ring(ui.painter(), ring.shrink(2.0), ROW_RADIUS - 2.0, self.theme.accent);
        }
        let mut at = pos2(rect.left() + PADDING.x, rect.center().y - text / 2.0);
        let height = title.size().y;
        ui.painter().galley(at, title, ink);
        at.y += height + 3.0;
        if let Some(about) = about {
            ui.painter().galley(at, about, theme::TEXT_SECONDARY);
        }
        if response.clicked() {
            self.nav.focus(id);
        }
        let value = Rect::from_min_max(pos2(rect.right() - PADDING.x - value, rect.top()), pos2(rect.right() - PADDING.x, rect.bottom()));
        let clicked = enabled && (response.clicked() || self.nav.confirmed(id));
        Row { value, clicked, lit, pointer: response.interact_pointer_pos().filter(|_| response.clicked()) }
    }

    /// Off and On. Left and Right pick one, Confirm or a click flips it. True when it changed.
    pub fn switch_row(&mut self, ui: &mut Ui, title: &str, about: &str, on: &mut bool) -> bool {
        let id = ui.id().with(("switch", title));
        self.switch_row_with_id(ui, id, title, about, on)
    }

    pub fn switch_row_with_id(&mut self, ui: &mut Ui, id: Id, title: &str, about: &str, on: &mut bool) -> bool {
        let row = self.row(ui, id, title, about, 90.0, true, true);
        let before = *on;
        match self.nav.adjustment(id) {
            turn if turn != 0.0 => *on = turn > 0.0,
            _ if row.clicked => *on = !*on,
            _ => {}
        }
        let track = Rect::from_center_size(row.value.right_center() - vec2(22.0, 0.0), vec2(44.0, 22.0));
        self.switch(ui, id, track, *on, row.lit > 0.5);
        let (text, color) = if *on { ("On", theme::TEXT) } else { ("Off", theme::TEXT_MUTED) };
        ui.painter().text(track.left_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, text, fonts::semibold(15.0), color);
        *on != before
    }

    /// One of several options, changed in place with Left and Right as in a console game's settings.
    /// Returns the new one.
    pub fn choice_row(&mut self, ui: &mut Ui, title: &str, about: &str, options: &[String], selected: Option<usize>) -> Option<usize> {
        const SLIDE: f32 = 0.18;
        let id = ui.id().with(("choice", title));
        let row = self.row(ui, id, title, about, VALUE, true, !options.is_empty());
        let (left, right) = (row.value.left() + 10.0, row.value.right() - 10.0);
        // A click on the left arrow goes back, anywhere else on.
        let back = row.pointer.is_some_and(|p| (p.x - left).abs() < 24.0);
        let step = match self.nav.adjustment(id) as isize {
            0 if row.clicked => if back { -1 } else { 1 },
            turn => turn,
        };
        let picked = (step != 0 && !options.is_empty()).then(|| cycle(selected, options.len(), step)).filter(|&i| Some(i) != selected);
        let now = ui.input(|i| i.time);
        if picked.is_some() {
            ui.data_mut(|d| d.insert_temp(id, (now, step.signum() as f32)));
        }
        let (since, direction) = ui.data(|d| d.get_temp::<(f64, f32)>(id)).unwrap_or((f64::MIN, 0.0));
        let moved = ease_out_cubic((now - since) as f32 / SLIDE);
        if moved < 1.0 {
            ui.ctx().request_repaint();
        }

        let shown = picked.or(selected);
        let middle = row.value.center() - vec2(0.0, if options.len() > 1 { 5.0 } else { 0.0 });
        let mut text = ui.painter().with_clip_rect(row.value.shrink2(vec2(24.0, 0.0)));
        text.multiply_opacity(moved);
        let label = shown.and_then(|i| options.get(i)).map_or("", String::as_str);
        let at = middle + vec2(18.0 * direction * (1.0 - moved), 0.0);
        text_elided(&text, at, Align2::CENTER_CENTER, label, fonts::semibold(15.0), theme::TEXT, row.value.width() - 56.0);
        if options.len() > 1 {
            for (x, glyph, towards) in [(left, "\u{E76B}", -1.0), (right, "\u{E76C}", 1.0)] {
                let nudge = if direction == towards { 4.0 * direction * (1.0 - moved) } else { 0.0 };
                let color = lerp_color(theme::TEXT_MUTED, theme::TEXT, row.lit);
                ui.painter().text(pos2(x + nudge, middle.y), Align2::CENTER_CENTER, glyph, fonts::icon(13.0), color);
            }
            // Which one of how many.
            let gap = (100.0 / options.len() as f32).min(10.0);
            for i in 0..options.len() {
                let dot = pos2(middle.x + (i as f32 - (options.len() - 1) as f32 / 2.0) * gap, middle.y + 17.0);
                let on = ui.ctx().animate_bool_with_time(id.with(("dot", i)), shown == Some(i), 0.14);
                ui.painter().circle_filled(dot, 2.0 + 0.8 * on, lerp_color(theme::TEXT_MUTED, self.theme.accent, on));
            }
        }
        picked
    }

    /// Something to do, with a short text before the arrow.
    pub fn action_row(&mut self, ui: &mut Ui, title: &str, about: &str, value: &str, enabled: bool) -> bool {
        let id = ui.id().with(("action", title));
        self.action_row_with_id(ui, id, title, about, value, enabled).1
    }

    /// Also tells where the value goes, for rows that draw their own.
    pub fn action_row_with_id(&mut self, ui: &mut Ui, id: Id, title: &str, about: &str, value: &str, enabled: bool) -> (Rect, bool) {
        let text = elided(ui.painter(), value, fonts::semibold(15.0), theme::TEXT_SECONDARY, VALUE - 30.0, 1);
        let room = if value.is_empty() { 150.0 } else { text.size().x + 30.0 };
        let row = self.row(ui, id, title, about, room, false, enabled);
        let color = if enabled { lerp_color(theme::TEXT_MUTED, theme::TEXT, row.lit) } else { theme::TEXT_MUTED };
        let arrow = row.value.right_center() - vec2(6.0 - 3.0 * row.lit, 0.0);
        if enabled {
            ui.painter().text(arrow, Align2::CENTER_CENTER, "\u{E76C}", fonts::icon(13.0), color);
        }
        let at = Align2::RIGHT_CENTER.anchor_size(arrow - vec2(18.0, 0.0), text.size());
        ui.painter().galley(at.min, text, theme::TEXT_SECONDARY);
        (row.value, row.clicked)
    }

    fn switch(&self, ui: &Ui, id: Id, track: Rect, on: bool, hovered: bool) {
        let accent = self.theme.accent;
        let t = ui.ctx().animate_bool_with_time(id.with("knob"), on, 0.14);
        let border = if hovered && !on { theme::TEXT_SECONDARY } else { lerp_color(theme::TEXT_MUTED, accent, t) };
        let painter = ui.painter();
        painter.rect(track, 11.0, lerp_color(theme::HOVER, theme::mix(theme::SURFACE, accent, 0.25), t), Stroke::new(1.5_f32, border), StrokeKind::Inside);
        let knob = pos2(track.left() + 11.0 + 22.0 * t, track.center().y);
        if on {
            glow(painter, knob, 8.0, accent);
        }
        painter.circle_filled(knob, 8.0, lerp_color(theme::TEXT_SECONDARY, accent, t));
    }

    pub fn slider(&mut self, ui: &mut Ui, salt: &str, value: &mut f64, range: std::ops::RangeInclusive<f64>, step: f64, width: f32) -> bool {
        let id = ui.id().with(("slider", salt));
        let (rect, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
        let response = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
        self.nav.item(ui, id, rect, true);
        if self.nav.shows_focus(id) {
            let ring = self.nav.ring(ui.ctx(), id, rect);
            focus_ring(ui.painter(), ring, 8.0, self.theme.accent);
        }
        let (min, max) = (*range.start(), *range.end());
        let before = *value;
        let line = rect.shrink2(vec2(8.0, 0.0));
        if let Some(pointer) = response.interact_pointer_pos() {
            let t = ((pointer.x - line.left()) / line.width()).clamp(0.0, 1.0) as f64;
            *value = min + (max - min) * t;
        }
        *value = (*value + step * self.nav.adjustment(id) as f64).clamp(min, max);

        let t = if max > min { ((*value - min) / (max - min)) as f32 } else { 0.0 };
        let knob = pos2(line.left() + line.width() * t, line.center().y);
        let painter = ui.painter();
        let bar = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
        painter.rect(bar, 2.0, theme::SURFACE, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
        painter.rect_filled(Rect::from_min_max(bar.min, pos2(knob.x, bar.bottom())), 2.0, self.theme.accent);
        glow(painter, knob, 8.0, self.theme.accent);
        painter.circle_filled(knob, 8.0, self.theme.accent);
        painter.circle_filled(knob, 3.0, theme::ON_ACCENT);
        *value != before
    }

    /// A single-line text box. Confirm starts editing.
    pub fn text_field(&mut self, ui: &mut Ui, salt: &str, text: &mut String, width: f32) -> Response {
        let (rect, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
        let id = ui.id().with(("text", salt));
        ui.painter().rect_filled(rect, 8.0, theme::SURFACE);
        let edit = egui::TextEdit::singleline(text)
            .id(id)
            .frame(false)
            .font(fonts::regular(self.text))
            .text_color(theme::TEXT)
            .vertical_align(egui::Align::Center)
            .margin(egui::Margin::symmetric(12, 0));
        let response = ui.put(rect, edit);
        self.nav.item(ui, id, rect, false);
        if self.nav.confirmed(id) {
            response.request_focus();
        }
        if response.gained_focus() {
            self.nav.focus(id);
        }
        let border = if response.has_focus() { self.theme.accent } else { theme::BORDER };
        ui.painter().rect_stroke(rect, 8.0, Stroke::new(1.0_f32, border), StrokeKind::Inside);
        if self.nav.shows_focus(id) {
            let ring = self.nav.ring(ui.ctx(), id, rect);
            focus_ring(ui.painter(), ring, 8.0, self.theme.accent);
        }
        response
    }
}

/// Play turning into Pause and back, as one shape. `t` is 0 for Play, 1 for Pause.
fn play_pause(painter: &Painter, rect: Rect, t: f32, color: Color32) {
    // Each half of the triangle becomes one of the bars. They overlap a little so no seam shows.
    const PLAY: [[(f32, f32); 4]; 2] = [
        [(0.0, 0.0), (6.3, 3.675), (6.3, 10.325), (0.0, 14.0)],
        [(5.9, 3.44), (12.0, 7.0), (12.0, 7.0), (5.9, 10.56)],
    ];
    const PAUSE: [[(f32, f32); 4]; 2] =
        [[(1.0, 0.0), (4.5, 0.0), (4.5, 14.0), (1.0, 14.0)], [(7.5, 0.0), (11.0, 0.0), (11.0, 14.0), (7.5, 14.0)]];
    let scale = rect.height() / 14.0;
    // A triangle looks off-centre unless it is nudged right.
    let corner = rect.center() - vec2(6.0, 7.0) * scale + vec2(1.3 * scale * (1.0 - t), 0.0);
    if t <= 0.0 {
        let arrow = [(0.0, 0.0), (12.0, 7.0), (0.0, 14.0)].map(|(x, y)| corner + vec2(x, y) * scale);
        painter.add(Shape::convex_polygon(arrow.to_vec(), color, Stroke::NONE));
        return;
    }
    for (play, pause) in PLAY.iter().zip(PAUSE) {
        let points = play.iter().zip(pause).map(|(a, b)| corner + vec2(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t) * scale);
        painter.add(Shape::convex_polygon(points.collect(), color, Stroke::NONE));
    }
}

/// The round play button. Its picture changes shape, and a ring runs outwards when it starts playing.
pub fn play_button(painter: &Painter, response: &Response, radius: f32, playing: bool, fill: Color32, ink: Color32) {
    let ctx = painter.ctx();
    let t = ctx.animate_bool_with_time_and_easing(response.id.with("playing"), playing, 0.24, egui::emath::easing::cubic_in_out);
    let pressed = ctx.animate_bool_with_time(response.id.with("pressed"), response.is_pointer_button_down_on(), 0.08);
    let centre = response.rect.center();
    let changing = 4.0 * t * (1.0 - t);
    let way = if playing { t } else { 1.0 - t };
    if changing > 0.0 {
        painter.circle_stroke(centre, radius * (1.0 + 0.45 * way), Stroke::new(2.0_f32, fill.gamma_multiply(1.0 - way)));
    }
    painter.circle_filled(centre, radius * (1.0 - 0.1 * pressed + 0.07 * changing), fill);
    play_pause(painter, Rect::from_center_size(centre, Vec2::splat(radius * 0.7)), t, ink);
}

/// How far a skip button's arrow jumps its way after a skip, for a moment.
pub fn skip_nudge(ctx: &egui::Context, skipped: Option<(Instant, bool)>, forward: bool) -> f32 {
    const LENGTH: f32 = 0.28;
    let Some((at, way)) = skipped else { return 0.0 };
    let t = at.elapsed().as_secs_f32() / LENGTH;
    if t >= 1.0 || way != forward {
        return 0.0;
    }
    ctx.request_repaint();
    (t * std::f32::consts::PI).sin() * if forward { 1.0 } else { -1.0 }
}

/// Fades what follows in `ui` in, and lets it rise the last bit to its place.
pub fn appear(ui: &mut Ui, since: Instant, length: f32) {
    let t = ease_out_cubic(since.elapsed().as_secs_f32() / length);
    if t < 1.0 {
        ui.multiply_opacity(t);
        ui.add_space(10.0 * (1.0 - t));
        ui.ctx().request_repaint();
    }
}

/// Three quarters of a circle going round, while something is on its way.
pub fn spinner(painter: &Painter, centre: Pos2, radius: f32, color: Color32) {
    let turn = painter.ctx().input(|i| i.time) as f32 * 4.5;
    let points = (0..=24).map(|i| centre + Vec2::angled(turn + i as f32 / 24.0 * 4.4) * radius).collect();
    painter.line(points, Stroke::new((radius * 0.16).max(1.5), color));
    painter.ctx().request_repaint();
}

pub fn focus_ring(painter: &Painter, rect: Rect, radius: f32, accent: Color32) {
    painter.rect_stroke(rect.expand(3.0), radius + 3.0, Stroke::new(2.0_f32, accent), StrokeKind::Middle);
}

/// The accent-coloured frame and glow around the selected game, `amount` of the way in. Leaves a gap to
/// the picture, so it shows on artwork of any colour.
pub fn accent_ring(painter: &Painter, rect: Rect, radius: f32, accent: Color32, amount: f32) {
    if amount <= 0.0 {
        return;
    }
    let ring = rect.expand(5.0);
    painter.add(Shadow { offset: [0, 0], blur: 28, spread: 2, color: accent.gamma_multiply(0.45 * amount) }.as_shape(ring, CornerRadius::from(radius + 5.0)));
    painter.rect_stroke(ring, radius + 5.0, Stroke::new(3.0_f32, accent.gamma_multiply(amount)), StrokeKind::Inside);
}

fn glow(painter: &Painter, centre: Pos2, radius: f32, color: Color32) {
    let rect = Rect::from_center_size(centre, Vec2::splat(radius * 2.0));
    painter.add(Shadow { offset: [0, 0], blur: 10, spread: 1, color: color.gamma_multiply(0.6) }.as_shape(rect, radius as u8));
}

/// The soft shadow under dialogs and menus.
pub fn drop_shadow(painter: &Painter, rect: Rect, radius: u8) {
    painter.add(Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(110) }.as_shape(rect, radius));
}

pub fn card(painter: &Painter, rect: Rect, radius: f32) {
    painter.rect(rect, radius, theme::RAISED, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
}

/// A flat square button showing one Segoe MDL2 glyph.
pub fn glyph_button(ui: &Ui, id: &str, rect: Rect, glyph: &str, size: f32, color: Color32, hover: Option<Color32>) -> Response {
    let response = ui.interact(rect, ui.id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    if let Some(fill) = hover.filter(|_| response.hovered()) {
        ui.painter().rect_filled(rect, 6.0, fill);
    }
    let color = if response.hovered() && hover.is_some() { theme::TEXT } else { color };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, fonts::icon(size), color);
    response
}

/// One line, cut off with an ellipsis. Returns the width used.
pub fn text_elided(painter: &Painter, at: Pos2, align: Align2, text: &str, font: FontId, color: Color32, max_width: f32) -> f32 {
    let galley = elided(painter, text, font, color, max_width, 1);
    let rect = align.anchor_size(at, galley.size());
    let width = galley.size().x;
    painter.galley(rect.min, galley, color);
    width
}

/// Wraps to at most `rows` lines, ending in an ellipsis if there is more.
pub fn elided(painter: &Painter, text: &str, font: FontId, color: Color32, max_width: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(drawable(text).into_owned(), font, color, max_width.max(1.0));
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = rows == 1;
    painter.layout_job(job)
}

/// Without the invisible characters that shade or join emoji. Here they would show as little boxes.
pub fn drawable(text: &str) -> std::borrow::Cow<'_, str> {
    let joins = |c: char| matches!(c, '\u{200D}' | '\u{FE00}'..='\u{FE0F}' | '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}');
    if text.contains(joins) { text.replace(joins, "").into() } else { text.into() }
}

/// A texture clipped to rounded corners. `cover` fills the rect and crops what sticks out; otherwise the
/// whole picture is fitted inside.
pub fn picture(painter: &Painter, texture: TextureId, size: Vec2, rect: Rect, radius: f32, cover: bool, zoom: f32, tint: Color32) {
    if size.x < 1.0 || size.y < 1.0 || rect.width() < 1.0 || rect.height() < 1.0 {
        return;
    }
    let (rect, uv) = if cover {
        (rect, cover_uv(size, rect.size(), zoom))
    } else {
        let fitted = size * (rect.width() / size.x).min(rect.height() / size.y) * zoom;
        (Rect::from_center_size(rect.center(), fitted), UNIT)
    };
    painter.add(RectShape::filled(rect, CornerRadius::from(radius), tint).with_texture(texture, uv));
}

/// The centred part of a picture that fills `target` without distortion.
pub fn cover_uv(picture: Vec2, target: Vec2, zoom: f32) -> Rect {
    let scale = (target.x / picture.x).max(target.y / picture.y) * zoom.max(1.0);
    let visible = vec2(target.x / (picture.x * scale), target.y / (picture.y * scale));
    Rect::from_center_size(pos2(0.5, 0.5), visible)
}

pub fn vertical_gradient(rect: Rect, top: Color32, bottom: Color32) -> Shape {
    quad(rect, [top, top, bottom, bottom])
}

pub fn horizontal_gradient(rect: Rect, left: Color32, right: Color32) -> Shape {
    quad(rect, [left, right, right, left])
}

/// Colours clockwise from the top left.
fn quad(rect: Rect, colors: [Color32; 4]) -> Shape {
    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    let mut mesh = Mesh::default();
    for (pos, color) in corners.into_iter().zip(colors) {
        mesh.vertices.push(Vertex { pos, uv: egui::epaint::WHITE_UV, color });
    }
    mesh.indices = vec![0, 1, 2, 0, 2, 3];
    Shape::mesh(mesh)
}

/// A rounded rectangle filled from its top-left corner to its bottom-right one.
pub fn gradient_rect(rect: Rect, radius: f32, from: Color32, to: Color32) -> Shape {
    let mut outline = Vec::new();
    egui::epaint::tessellator::path::rounded_rectangle(&mut outline, rect, CornerRadius::from(radius).into());
    gradient_polygon(&outline, |p| {
        let t = ((p.x - rect.left()) / rect.width() + (p.y - rect.top()) / rect.height()) / 2.0;
        lerp_color(from, to, t)
    })
}

/// A convex polygon with a colour per corner.
pub fn gradient_polygon(points: &[Pos2], color: impl Fn(Pos2) -> Color32) -> Shape {
    let mut mesh = Mesh::default();
    for &pos in points {
        mesh.vertices.push(Vertex { pos, uv: egui::epaint::WHITE_UV, color: color(pos) });
    }
    for i in 2..points.len() as u32 {
        mesh.indices.extend([0, i - 1, i]);
    }
    Shape::mesh(mesh)
}

/// Also blends alpha, unlike `theme::mix`.
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(channel(a.r(), b.r()), channel(a.g(), b.g()), channel(a.b(), b.b()), channel(a.a(), b.a()))
}

pub fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_lose_what_cannot_be_drawn() {
        assert_eq!(drawable("\u{1F977}\u{1F3FF} mix \u{2764}\u{FE0F}"), "\u{1F977} mix \u{2764}");
        assert!(matches!(drawable("plain"), std::borrow::Cow::Borrowed(_)));
    }

    #[test]
    fn options_go_round() {
        assert_eq!([cycle(Some(0), 3, -1), cycle(Some(2), 3, 1), cycle(Some(0), 3, 1)], [2, 0, 1]);
        assert_eq!([cycle(None, 3, 1), cycle(None, 3, -1)], [0, 2]);
    }

    #[test]
    fn covers_without_distortion() {
        let uv = cover_uv(vec2(200.0, 100.0), vec2(100.0, 100.0), 1.0);
        assert_eq!((uv.width(), uv.height(), uv.center()), (0.5, 1.0, pos2(0.5, 0.5)));
        let zoomed = cover_uv(vec2(100.0, 100.0), vec2(50.0, 50.0), 2.0);
        assert_eq!((zoomed.width(), zoomed.height()), (0.5, 0.5));
    }
}
