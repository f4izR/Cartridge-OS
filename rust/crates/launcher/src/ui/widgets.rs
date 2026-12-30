use super::fonts;
use super::icons::{Icon, Icons};
use super::nav::Nav;
use crate::services::theme::{self, Theme};
use egui::epaint::{Mesh, RectShape, Shadow, Vertex};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Painter, Pos2, Rect, Response, Sense, Shape,
    Stroke, StrokeKind, TextureId, Ui, Vec2,
};

pub const UNIT: Rect = Rect { min: Pos2::ZERO, max: pos2(1.0, 1.0) };

/// What the widgets of a panel or dialog share.
pub struct Kit<'a> {
    pub nav: &'a mut Nav,
    pub icons: &'a mut Icons,
    pub theme: Theme,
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
            focus_ring(ui.painter(), rect, radius, self.theme.accent);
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
        let galley = ui.painter().layout_no_wrap(text.into(), fonts::semibold(13.0), color);
        let size = vec2(width.unwrap_or(galley.size().x + 32.0), galley.size().y + 18.0);
        let id = ui.id().with(("button", text));
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        if !enabled {
            let painter = ui.painter();
            painter.rect_filled(rect, 8.0, theme::HOVER);
            painter.text(rect.center(), Align2::CENTER_CENTER, text, fonts::semibold(13.0), theme::TEXT_MUTED);
            return false;
        }
        let (response, clicked) = self.interact(ui, id, rect, 8.0);
        match style {
            ButtonStyle::Primary => {
                let (from, to) = if response.is_pointer_button_down_on() {
                    (self.theme.accent_pressed, self.theme.accent_pressed)
                } else if response.hovered() {
                    (self.theme.accent_hover, self.theme.accent_hover)
                } else {
                    (self.theme.accent, self.theme.deep)
                };
                ui.painter().add(gradient_rect(rect, 8.0, from, to));
            }
            ButtonStyle::Secondary => {
                let fill = if response.hovered() { theme::BORDER } else { theme::HOVER };
                ui.painter().rect_filled(rect, 8.0, fill);
            }
            ButtonStyle::Solid(color) => {
                let fill = if response.hovered() { theme::mix(color, Color32::WHITE, 0.15) } else { color };
                ui.painter().rect_filled(rect, 8.0, fill);
            }
        }
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
        clicked
    }

    /// The label wraps; the whole row toggles.
    pub fn toggle(&mut self, ui: &mut Ui, text: &str, size: f32, on: &mut bool) -> bool {
        let id = ui.id().with(("toggle", text));
        self.toggle_with_id(ui, id, text, size, on)
    }

    pub fn toggle_with_id(&mut self, ui: &mut Ui, id: Id, text: &str, size: f32, on: &mut bool) -> bool {
        let wrap = (ui.available_width() - 56.0).max(40.0);
        let galley = ui.painter().layout(text.into(), fonts::regular(size), theme::TEXT_SECONDARY, wrap);
        let height = galley.size().y.max(22.0);
        let (rect, _) = ui.allocate_exact_size(vec2(54.0 + galley.size().x, height), Sense::hover());
        let (response, clicked) = self.interact(ui, id, rect.expand2(vec2(4.0, 3.0)), 8.0);
        if clicked {
            *on = !*on;
        }
        let track = Rect::from_min_size(pos2(rect.left(), rect.center().y - 11.0), vec2(44.0, 22.0));
        self.switch(ui, id, track, *on, response.hovered());
        ui.painter().galley(pos2(track.right() + 10.0, rect.center().y - galley.size().y / 2.0), galley, theme::TEXT_SECONDARY);
        clicked
    }

    fn switch(&self, ui: &Ui, id: Id, track: Rect, on: bool, hovered: bool) {
        let accent = self.theme.accent;
        let t = ui.ctx().animate_bool_with_time(id.with("knob"), on, 0.12);
        let fill = if on { theme::mix(theme::SURFACE, accent, 0.15) } else { theme::SURFACE };
        let border = if on || hovered { accent } else { theme::BORDER };
        let painter = ui.painter();
        painter.rect(track, 11.0, fill, Stroke::new(1.5_f32, border), StrokeKind::Inside);
        let knob = pos2(track.left() + 11.0 + 22.0 * t, track.center().y);
        if on {
            glow(painter, knob, 8.0, accent);
        }
        painter.circle_filled(knob, 8.0, if on { accent } else { theme::TEXT_MUTED });
    }

    /// A drop-down list. It opens in place, pushing the rest down, so the D-pad can walk through it.
    /// Returns the index picked.
    pub fn combo(&mut self, ui: &mut Ui, salt: &str, options: &[String], selected: Option<usize>, width: f32) -> Option<usize> {
        let id = ui.id().with(("combo", salt));
        let (rect, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
        let (_, clicked) = self.interact(ui, id, rect, 8.0);
        let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        if clicked {
            open = !open;
        }
        let painter = ui.painter();
        painter.rect(rect, 8.0, theme::SURFACE, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
        let label = selected.and_then(|i| options.get(i)).map_or("", String::as_str);
        text_elided(painter, rect.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, label, fonts::regular(13.0), theme::TEXT, width - 40.0);
        let arrow = Rect::from_center_size(rect.right_center() - vec2(16.0, 0.0), vec2(8.0, 5.0));
        self.icons.paint(painter, Icon::DropDown, arrow, theme::TEXT_SECONDARY);

        let mut picked = None;
        if open {
            ui.add_space(4.0);
            let list = Rect::from_min_size(ui.cursor().min, vec2(width, options.len() as f32 * 34.0 + 8.0));
            ui.allocate_rect(list, Sense::hover());
            ui.painter().rect(list, 8.0, theme::RAISED, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
            for (i, option) in options.iter().enumerate() {
                let row = Rect::from_min_size(list.min + vec2(4.0, 4.0 + i as f32 * 34.0), vec2(width - 8.0, 34.0)).shrink2(vec2(0.0, 1.0));
                let (response, clicked) = self.interact(ui, id.with(i), row, 5.0);
                if response.hovered() || selected == Some(i) {
                    ui.painter().rect_filled(row, 5.0, theme::HOVER);
                }
                text_elided(ui.painter(), row.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, option, fonts::regular(13.0), theme::TEXT, row.width() - 20.0);
                if clicked {
                    picked = Some(i);
                    open = false;
                    self.nav.focus(id);
                }
            }
        }
        ui.data_mut(|d| d.insert_temp(id, open));
        picked.filter(|_| picked != selected)
    }

    pub fn slider(&mut self, ui: &mut Ui, salt: &str, value: &mut f64, range: std::ops::RangeInclusive<f64>, step: f64, width: f32) -> bool {
        let id = ui.id().with(("slider", salt));
        let (rect, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
        let response = ui.interact(rect, id, Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
        self.nav.item(ui, id, rect, true);
        if self.nav.shows_focus(id) {
            focus_ring(ui.painter(), rect, 8.0, self.theme.accent);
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
            .font(fonts::regular(13.0))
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
            focus_ring(ui.painter(), rect, 8.0, self.theme.accent);
        }
        response
    }
}

pub fn focus_ring(painter: &Painter, rect: Rect, radius: f32, accent: Color32) {
    painter.rect_stroke(rect.expand(3.0), radius + 3.0, Stroke::new(2.0_f32, accent), StrokeKind::Middle);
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

/// A round button without focus handling, for the main screens. Returns the response for tooltips.
pub fn circle_button(ui: &Ui, icons: &mut Icons, theme: &Theme, id: &str, centre: Pos2, diameter: f32, icon: Icon, tint_alpha: f32) -> Response {
    let rect = Rect::from_center_size(centre, Vec2::splat(diameter));
    let response = ui.interact(rect, ui.id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let fill = if response.is_pointer_button_down_on() {
        theme.accent_pressed
    } else if response.hovered() {
        theme.accent_hover
    } else {
        theme.accent
    };
    ui.painter().circle_filled(centre, diameter / 2.0, fill.gamma_multiply(tint_alpha));
    // A triangle looks off-centre unless it is nudged right.
    let nudge = if icon == Icon::Play { 1.5 } else { 0.0 };
    let glyph = Rect::from_center_size(centre + vec2(nudge, 0.0), vec2(13.0, 14.0));
    icons.paint(ui.painter(), icon, glyph, theme::ON_ACCENT.gamma_multiply(tint_alpha));
    response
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
    let mut job = egui::text::LayoutJob::simple(text.into(), font, color, max_width.max(1.0));
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = rows == 1;
    painter.layout_job(job)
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
fn cover_uv(picture: Vec2, target: Vec2, zoom: f32) -> Rect {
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
    fn covers_without_distortion() {
        let uv = cover_uv(vec2(200.0, 100.0), vec2(100.0, 100.0), 1.0);
        assert_eq!((uv.width(), uv.height(), uv.center()), (0.5, 1.0, pos2(0.5, 0.5)));
        let zoomed = cover_uv(vec2(100.0, 100.0), vec2(50.0, 50.0), 2.0);
        assert_eq!((zoomed.width(), zoomed.height()), (0.5, 0.5));
    }
}
