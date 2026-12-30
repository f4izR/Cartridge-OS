use super::widgets::{glyph_button, UNIT};
use super::{fonts, Cmd, Modal, Screen, State};
use crate::input::Action;
use crate::model::Model;
use crate::services::{asset, artwork_cache, theme};
use egui::{pos2, vec2, Align2, Color32, CursorIcon, FontId, Painter, Rect, Sense, Stroke, StrokeKind, Ui};

/// Space the header takes at the top, margins included.
pub const HEIGHT: f32 = 74.0;
const TOP: f32 = 20.0;
const ROW: f32 = 44.0;
const SIDE: f32 = 24.0;
const TABS: [(&str, &str); 3] = [("\u{E80F}", "Home"), ("\u{E823}", "Recently Played"), ("\u{E82D}", "Library")];

pub fn show(state: &mut State, ui: &mut Ui, screen: Rect, model: &mut Model, commands: &mut Vec<Cmd>) {
    let row = Rect::from_min_max(pos2(screen.left() + SIDE, TOP), pos2(screen.right() - SIDE, TOP + ROW));
    logo(state, ui, row);
    tabs(state, ui, row, model);
    pills(state, ui, row, model, commands);
}

fn logo(state: &mut State, ui: &Ui, row: Rect) {
    if state.logo.is_none() {
        // 80 rows is twice the size it is shown at.
        state.logo = artwork_cache::decode(&asset("logo-with-name.png")).map(|image| {
            let small = image.resize(2000, 80, image::imageops::FilterType::CatmullRom).into_rgba8();
            ui.ctx().load_texture("logo", artwork_cache::to_color_image(small), egui::TextureOptions::LINEAR)
        });
    }
    if let Some(logo) = &state.logo {
        let size = logo.size_vec2() * (40.0 / logo.size_vec2().y);
        let rect = Rect::from_min_size(pos2(row.left(), row.center().y - 20.0), size);
        ui.painter().image(logo.id(), rect, UNIT, Color32::WHITE);
    }
}

fn tabs(state: &mut State, ui: &mut Ui, row: Rect, model: &mut Model) {
    let font = fonts::semibold(13.0);
    let widths = TABS.map(|(_, name)| text_width(ui.painter(), name, &font) + 22.0 + 34.0);
    let total = widths.iter().sum::<f32>() + 10.0;
    let bar = Rect::from_center_size(row.center(), vec2(total, ROW));
    ui.painter().rect(bar, 22.0, theme::RAISED, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);

    let mut x = bar.left() + 5.0;
    for ((glyph, name), (screen, width)) in TABS.into_iter().zip(Screen::ALL.into_iter().zip(widths)) {
        let tab = Rect::from_min_size(pos2(x, bar.top() + 5.0), vec2(width, ROW - 10.0));
        x += width;
        let response = ui.interact(tab, ui.id().with(name), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let selected = state.screen == screen;
        if selected || response.hovered() {
            let border = if selected { model.theme.accent } else { Color32::TRANSPARENT };
            ui.painter().rect(tab, 17.0, theme::HOVER, Stroke::new(1.0_f32, border), StrokeKind::Inside);
        }
        let color = if selected { theme::TEXT } else { theme::TEXT_SECONDARY };
        let left = pos2(tab.left() + 17.0, tab.center().y);
        ui.painter().text(left, Align2::LEFT_CENTER, glyph, fonts::icon(14.0), color);
        ui.painter().text(left + vec2(22.0, 0.0), Align2::LEFT_CENTER, name, font.clone(), color);
        if response.clicked() {
            state.set_screen(model, screen);
        }
    }
    if model.controller_connected() {
        let (previous, next) = (model.label(Action::PreviousTab), model.label(Action::NextTab));
        badge(ui.painter(), pos2(bar.left() - 10.0 - badge_width(ui.painter(), previous), row.center().y), previous);
        badge(ui.painter(), pos2(bar.right() + 10.0, row.center().y), next);
    }
}

/// Status and buttons, laid out from the right edge inwards.
fn pills(state: &mut State, ui: &mut Ui, row: Rect, model: &mut Model, commands: &mut Vec<Cmd>) {
    let mut right = row.right();
    let button = |right: f32| Rect::from_center_size(pos2(right - 18.0, row.center().y), vec2(36.0, 36.0));
    if glyph_button(ui, "power", button(right), "\u{E7E8}", 14.0, theme::TEXT_SECONDARY, Some(theme::ERROR))
        .on_hover_text("Power (Guide button / F4)")
        .clicked()
    {
        state.modal = Some(Modal::Power);
    }
    right -= 36.0;
    if glyph_button(ui, "settings", button(right), "\u{E713}", 14.0, theme::TEXT_SECONDARY, Some(theme::HOVER))
        .on_hover_text("Settings")
        .clicked()
    {
        state.settings_open = !state.settings_open;
    }
    right -= 36.0 + 16.0;

    // Clock over date
    let now = chrono::Local::now();
    let (time, date) = (now.format("%I:%M %P").to_string(), now.format("%a, %-d %b").to_string().to_uppercase());
    let (time_font, date_font) = (fonts::semibold(13.0), fonts::regular(9.0));
    let width = text_width(ui.painter(), &time, &time_font).max(text_width(ui.painter(), &date, &date_font));
    let pill = pill(ui.painter(), &mut right, row, width + 28.0);
    ui.painter().text(pill.center() - vec2(0.0, 6.0), Align2::CENTER_CENTER, time, time_font, theme::TEXT);
    ui.painter().text(pill.center() + vec2(0.0, 9.0), Align2::CENTER_CENTER, date, date_font, theme::TEXT_MUTED);

    if state.screen == Screen::Library {
        search_pill(state, ui, &mut right, row, model);
    }

    let (label, color) = if model.online { ("ONLINE", theme::TEXT_SECONDARY) } else { ("OFFLINE", theme::ERROR) };
    status_pill(ui, &mut right, row, ("\u{E701}", fonts::icon(14.0), color), (label, fonts::semibold(12.0), theme::TEXT_SECONDARY));
    if let Some((glyph, percent)) = model.battery() {
        let percent = format!("{percent}%");
        status_pill(ui, &mut right, row, (glyph, fonts::regular(14.0), theme::TEXT), (&percent, fonts::semibold(13.0), theme::TEXT));
    }
    let accent = model.theme.accent;
    if model.cursor_locked {
        status_pill(ui, &mut right, row, ("\u{E72E}", fonts::icon(14.0), accent), ("CURSOR LOCKED", fonts::semibold(11.0), accent));
    }
    if let Some(title) = model.running_title.clone() {
        for (id, glyph, label, color, command) in [
            ("close", "\u{E711}", "Close Game", theme::ERROR, Cmd::QuitGame),
            ("resume", "\u{E768}", "Resume Game", accent, Cmd::ResumeGame),
        ] {
            let pill = status_pill(ui, &mut right, row, (glyph, fonts::icon(14.0), color), (label, fonts::semibold(11.0), color));
            let response = ui.interact(pill, ui.id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            if response.on_hover_text(&title).clicked() {
                commands.push(command);
            }
        }
    }
}

fn search_pill(state: &mut State, ui: &mut Ui, right: &mut f32, row: Rect, model: &mut Model) {
    let pill = pill(ui.painter(), right, row, if state.search_open { 192.0 } else { 42.0 });
    let icon = Rect::from_center_size(pos2(pill.left() + 21.0, pill.center().y), vec2(28.0, 28.0));
    if glyph_button(ui, "search", icon, "\u{E721}", 14.0, theme::TEXT_SECONDARY, None).on_hover_text("Search").clicked() {
        state.set_search(model, !state.search_open);
    }
    if !state.search_open {
        return;
    }
    let field = Rect::from_min_size(pos2(icon.right() + 4.0, pill.top() + 6.0), vec2(140.0, ROW - 12.0));
    let id = ui.id().with("search box");
    let edit = egui::TextEdit::singleline(&mut model.library.search)
        .id(id)
        .frame(false)
        .font(fonts::regular(13.0))
        .text_color(theme::TEXT)
        .vertical_align(egui::Align::Center);
    let response = ui.put(field, edit);
    state.nav.item(ui, id, field, false);
    if std::mem::take(&mut state.focus_search) || state.nav.confirmed(id) {
        response.request_focus();
        state.nav.focus(id);
    }
    if state.nav.shows_focus(id) && !response.has_focus() {
        super::widgets::focus_ring(ui.painter(), pill.shrink(3.0), 15.0, model.theme.accent);
    }
}

/// The on-screen keyboard under the search box, for controllers.
pub fn search_keyboard(state: &mut State, ctx: &egui::Context, model: &mut Model) {
    const KEY: f32 = 30.0;
    const GAP: f32 = 4.0;
    let screen = ctx.content_rect();
    let size = vec2(10.0 * (KEY + GAP) + 20.0, 4.0 * (KEY + GAP) + 24.0);
    let panel = Rect::from_min_size(pos2(screen.right() - SIDE - size.x, HEIGHT), size);
    let area = egui::Area::new("search keyboard".into()).order(egui::Order::Middle).fixed_pos(panel.min);
    area.show(ctx, |ui| {
        ui.allocate_rect(panel, Sense::click());
        super::widgets::card(ui.painter(), panel, 10.0);
        let mut key = |ui: &mut Ui, label: &str, at: egui::Pos2, width: f32| {
            let rect = Rect::from_min_size(at, vec2(width, KEY));
            let id = ui.id().with(label);
            let response = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            state.nav.item(ui, id, rect, false);
            let focused = state.nav.shows_focus(id);
            let border = if focused || response.hovered() { model.theme.accent } else { theme::BORDER };
            let width = if focused { 2.0_f32 } else { 1.0 };
            ui.painter().rect(rect, 6.0, theme::HOVER, Stroke::new(width, border), StrokeKind::Inside);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, fonts::semibold(13.0), theme::TEXT);
            response.clicked() || state.nav.confirmed(id)
        };
        let origin = panel.min + vec2(12.0, 12.0);
        for (line, (letters, indent)) in [("QWERTYUIOP", 0.0), ("ASDFGHJKL", 15.0), ("ZXCVBNM", 45.0)].into_iter().enumerate() {
            for (i, letter) in letters.chars().enumerate() {
                let at = origin + vec2(indent + i as f32 * (KEY + GAP), line as f32 * (KEY + GAP));
                if key(ui, &letter.to_string(), at, KEY) {
                    model.library.search.push(letter);
                }
            }
        }
        let y = 3.0 * (KEY + GAP) + 4.0;
        if key(ui, "Space", origin + vec2(0.0, y), 140.0) {
            model.library.search.push(' ');
        }
        if key(ui, "⌫", origin + vec2(144.0, y), 60.0) {
            model.library.search.pop();
        }
        if key(ui, "Done", origin + vec2(208.0, y), 70.0) {
            state.search_open = false;
            model.library.search.clear();
        }
    });
}

/// The strip at the bottom that says what the buttons do here.
pub fn hints(state: &State, ui: &Ui, screen: Rect, model: &Model) {
    let library = state.screen == Screen::Library;
    let hints: Vec<(&str, &str)> = [
        (true, Action::Confirm, "Select"),
        (true, Action::Back, "Back"),
        (library, Action::Secondary, "Add Game"),
        (library, Action::Menu, "Options"),
        (library && model.controller_connected(), Action::ToggleSearch, "Search"),
        (true, Action::ToggleSettings, "Settings"),
    ]
    .into_iter()
    .filter(|(shown, ..)| *shown)
    .map(|(_, action, text)| (model.label(action), text))
    .collect();

    let painter = ui.painter();
    let font = fonts::regular(11.0);
    let width_of = |(label, text): &(&str, &str)| badge_width(painter, label) + 6.0 + text_width(painter, text, &font);
    let width = hints.iter().map(width_of).sum::<f32>() + 16.0 * (hints.len() - 1) as f32 + 30.0;
    let bar = Rect::from_center_size(pos2(screen.center().x, screen.bottom() - 14.0 - 20.0), vec2(width, 40.0));
    painter.rect(bar, 18.0, theme::RAISED.gamma_multiply(0.9), Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
    let mut x = bar.left() + 15.0;
    for (label, text) in hints {
        x += badge(painter, pos2(x, bar.center().y), label) + 6.0;
        x = painter.text(pos2(x, bar.center().y), Align2::LEFT_CENTER, text, font.clone(), theme::TEXT_SECONDARY).right() + 16.0;
    }
}

fn pill(painter: &Painter, right: &mut f32, row: Rect, width: f32) -> Rect {
    let rect = Rect::from_min_max(pos2(*right - width, row.top()), pos2(*right, row.bottom()));
    painter.rect(rect, 18.0, theme::RAISED, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
    *right -= width + 8.0;
    rect
}

type Text<'a> = (&'a str, FontId, Color32);

fn status_pill(ui: &Ui, right: &mut f32, row: Rect, icon: Text, label: Text) -> Rect {
    let painter = ui.painter();
    let icon_width = text_width(painter, icon.0, &icon.1);
    let rect = pill(painter, right, row, icon_width + 6.0 + text_width(painter, label.0, &label.1) + 30.0);
    let left = rect.left_center() + vec2(15.0, 0.0);
    painter.text(left, Align2::LEFT_CENTER, icon.0, icon.1, icon.2);
    painter.text(left + vec2(icon_width + 6.0, 0.0), Align2::LEFT_CENTER, label.0, label.1, label.2);
    rect
}

fn text_width(painter: &Painter, text: &str, font: &FontId) -> f32 {
    painter.layout_no_wrap(text.into(), font.clone(), Color32::WHITE).size().x
}

fn badge_width(painter: &Painter, label: &str) -> f32 {
    (text_width(painter, label, &fonts::semibold(11.0)) + 14.0).max(26.0)
}

/// A button name in a little key cap. Returns its width.
fn badge(painter: &Painter, left_centre: egui::Pos2, label: &str) -> f32 {
    let width = badge_width(painter, label);
    let rect = Rect::from_min_size(left_centre - vec2(0.0, 11.0), vec2(width, 22.0));
    painter.rect(rect, 6.0, theme::HOVER, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, label, fonts::semibold(11.0), theme::TEXT);
    width
}
