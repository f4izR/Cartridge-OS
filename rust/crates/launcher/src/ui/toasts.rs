use super::fonts;
use super::widgets::{card, elided, glyph_button};
use crate::model::Model;
use crate::services::theme;
use egui::{pos2, vec2, Align2, Color32, Context, CursorIcon, Id, Order, Rect, Sense};

struct Banner<'a> {
    id: &'static str,
    /// Distance from the top, or from the bottom when negative.
    offset: f32,
    fill: Color32,
    ink: Color32,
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

pub fn show(ctx: &Context, model: &mut Model) {
    if let Some((text, _)) = &model.error {
        let banner = Banner { id: "error", offset: 20.0, fill: theme::ERROR, ink: Color32::WHITE, glyph: "\u{E783}", text, button: None };
        if banner.show(ctx) == Click::Dismiss {
            model.error = None;
        }
    }
    if let Some((text, _)) = &model.status {
        let banner = Banner { id: "status", offset: 70.0, fill: theme::SUCCESS, ink: Color32::BLACK, glyph: "\u{E73E}", text, button: None };
        if banner.show(ctx) == Click::Dismiss {
            model.status = None;
        }
    }
    if let Some(update) = &model.update {
        let text = format!("Cartridge OS {} is available.", update.version);
        let button = if model.downloading_update { ("Downloading...", false) } else { ("Download", true) };
        let banner = Banner {
            id: "update",
            offset: -20.0,
            fill: model.theme.accent,
            ink: Color32::BLACK,
            glyph: "\u{E895}",
            text: &text,
            button: Some(button),
        };
        match banner.show(ctx) {
            Click::Dismiss => model.update = None,
            Click::Button => model.install_update(),
            Click::None => {}
        }
    }
}

impl Banner<'_> {
    fn show(&self, ctx: &Context) -> Click {
        let screen = ctx.content_rect();
        let area = egui::Area::new(Id::new(self.id)).order(Order::Tooltip).fixed_pos(screen.min);
        area.show(ctx, |ui| {
            let painter = ui.painter().clone();
            let text = elided(&painter, self.text, fonts::regular(13.0), self.ink, 520.0, 3);
            let label = self.button.map(|(label, _)| painter.layout_no_wrap(label.into(), fonts::semibold(13.0), theme::TEXT));
            let button_width = label.as_ref().map_or(0.0, |l| l.size().x + 34.0);
            let size = vec2(26.0 + text.size().x + button_width + 34.0 + 32.0, text.size().y.max(24.0) + 20.0);
            let y = if self.offset >= 0.0 { screen.top() + self.offset } else { screen.bottom() + self.offset - size.y };
            let rect = Rect::from_min_size(pos2(screen.center().x - size.x / 2.0, y), size);
            ui.allocate_rect(rect, Sense::click());
            painter.rect_filled(rect, 10.0, self.fill);

            let left = rect.left_center() + vec2(16.0, 0.0);
            painter.text(left, Align2::LEFT_CENTER, self.glyph, fonts::icon(16.0), self.ink);
            painter.galley(pos2(left.x + 26.0, rect.center().y - text.size().y / 2.0), text, self.ink);
            let close = Rect::from_center_size(rect.right_center() - vec2(28.0, 0.0), vec2(24.0, 24.0));
            let mut click = Click::None;
            if let (Some(label), Some((_, enabled))) = (label, self.button) {
                let button = Rect::from_min_max(
                    pos2(close.left() - 10.0 - label.size().x - 20.0, rect.center().y - 14.0),
                    pos2(close.left() - 10.0, rect.center().y + 14.0),
                );
                let response = ui.interact(button, ui.id().with("button"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                card(&painter, button, 6.0);
                painter.galley(button.center() - label.size() / 2.0, label, theme::TEXT);
                if response.clicked() && enabled {
                    click = Click::Button;
                }
            }
            if glyph_button(ui, "dismiss", close, "\u{E711}", 14.0, self.ink, None).on_hover_text("Dismiss").clicked() {
                click = Click::Dismiss;
            }
            click
        })
        .inner
    }
}
