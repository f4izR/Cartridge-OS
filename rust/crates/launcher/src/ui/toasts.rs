//! Messages stacked under the clock.

use super::fonts;
use super::widgets::{drop_shadow, ease_out_cubic, elided, glyph_button};
use super::Layout;
use crate::model::Model;
use crate::services::theme;
use egui::{pos2, vec2, Align2, Color32, Context, CursorIcon, Id, Order, Rect, Sense, Stroke, StrokeKind, Vec2};

const WIDTH: f32 = 380.0;
const PADDING: f32 = 12.0;
const ICON: f32 = 36.0;
const RADIUS: f32 = 14.0;

struct Toast<'a> {
    id: &'static str,
    color: Color32,
    glyph: &'a str,
    text: &'a str,
    button: Option<(&'a str, bool)>,
}

#[derive(PartialEq)]
enum Click {
    None,
    Dismiss,
    Button,
}

pub fn show(ctx: &Context, layout: Layout, model: &mut Model) {
    let mut corner = pos2(layout.screen.right() - layout.margin, layout.header_row().bottom() + 24.0 * layout.text);
    if let Some((text, _)) = &model.error {
        let toast = Toast { id: "error", color: theme::ERROR, glyph: "\u{E783}", text, button: None };
        if toast.show(ctx, &mut corner) == Click::Dismiss {
            model.error = None;
        }
    }
    if let Some((text, _)) = &model.status {
        let toast = Toast { id: "status", color: theme::SUCCESS, glyph: "\u{E73E}", text, button: None };
        if toast.show(ctx, &mut corner) == Click::Dismiss {
            model.status = None;
        }
    }
    if let Some(update) = &model.update {
        let text = format!("Cartridge OS {} is available.", update.version);
        let button = if model.downloading_update { ("Downloading…", false) } else { ("Download", true) };
        let toast = Toast { id: "update", color: model.theme.accent, glyph: "\u{E896}", text: &text, button: Some(button) };
        match toast.show(ctx, &mut corner) {
            Click::Dismiss => model.update = None,
            Click::Button => model.install_update(),
            Click::None => {}
        }
    }
}

impl Toast<'_> {
    /// Draws it with its top right corner at `corner`, then moves `corner` below it.
    fn show(&self, ctx: &Context, corner: &mut egui::Pos2) -> Click {
        let at = *corner;
        // Slides in from the right. Forgotten once the message is gone, so the next one slides in too.
        let (id, frame) = (Id::new(self.id), ctx.cumulative_pass_nr());
        let now = ctx.input(|i| i.time);
        let since = ctx.data_mut(|d| {
            let seen = d.get_temp::<(u64, f64)>(id).filter(|(last, _)| frame <= last + 2);
            let since = seen.map_or(now, |(_, since)| since);
            d.insert_temp(id, (frame, since));
            since
        });
        let t = ease_out_cubic((now - since) as f32 / 0.25);
        if t < 1.0 {
            ctx.request_repaint();
        }
        let area = egui::Area::new(id).order(Order::Tooltip).fixed_pos(ctx.content_rect().min).constrain(false);
        area.show(ctx, |ui| {
            ui.set_opacity(t);
            let painter = ui.painter().clone();
            let left = PADDING + ICON + 14.0;
            let text = elided(&painter, self.text, fonts::regular(15.0), theme::TEXT, WIDTH - left - 44.0, 4);
            let button_height = if self.button.is_some() { 46.0 } else { 0.0 };
            let line = text.size().y.max(ICON);
            let size = vec2(WIDTH, line + 2.0 * PADDING + button_height);
            let rect = Rect::from_min_size(pos2(at.x - WIDTH + 24.0 * (1.0 - t), at.y), size);
            corner.y = rect.bottom() + 10.0;
            ui.allocate_rect(rect, Sense::click());
            drop_shadow(&painter, rect, RADIUS as u8);
            painter.rect(rect, RADIUS, theme::SURFACE, Stroke::new(1.0_f32, theme::HAIRLINE), StrokeKind::Inside);

            let icon = Rect::from_min_size(rect.min + Vec2::splat(PADDING), Vec2::splat(ICON));
            painter.rect_filled(icon, RADIUS - PADDING + 6.0, self.color.gamma_multiply(0.18));
            painter.text(icon.center(), Align2::CENTER_CENTER, self.glyph, fonts::icon(17.0), self.color);
            painter.galley(pos2(rect.left() + left, rect.top() + PADDING + (line - text.size().y) / 2.0), text, theme::TEXT);

            let mut click = Click::None;
            if let Some((label, enabled)) = self.button {
                let ink = if enabled { theme::ON_ACCENT } else { theme::TEXT_SECONDARY };
                let label = painter.layout_no_wrap(label.into(), fonts::semibold(14.0), ink);
                let button = Rect::from_min_size(pos2(rect.left() + left, rect.bottom() - PADDING - 36.0), vec2(label.size().x + 32.0, 36.0));
                painter.rect_filled(button, 18.0, if enabled { self.color } else { theme::HOVER });
                painter.galley(button.center() - label.size() / 2.0, label, ink);
                let response = ui.interact(button, ui.id().with("button"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                if response.clicked() && enabled {
                    click = Click::Button;
                }
            }
            let close = Rect::from_center_size(pos2(rect.right() - 24.0, icon.center().y), Vec2::splat(32.0));
            if glyph_button(ui, "dismiss", close, "\u{E711}", 12.0, theme::TEXT_SECONDARY, Some(theme::HOVER)).on_hover_text("Dismiss").clicked() {
                click = Click::Dismiss;
            }
            click
        })
        .inner
    }
}
