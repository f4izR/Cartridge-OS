use super::widgets::{glyph_button, UNIT};
use super::voice::VoicePanel;
use super::{fonts, update, Cmd, Layout, Modal, Screen, State};
use crate::input::Action;
use crate::model::Model;
use crate::platform::system::Battery;
use crate::services::connectivity::Connection;
use crate::services::{asset, artwork_cache, theme};
use cartridge_core::updates::UpdateState;
use egui::{pos2, vec2, Align2, Color32, CursorIcon, FontId, Painter, Rect, Sense, Stroke, StrokeKind, Ui};

/// The pages in the middle of the header. Settings has its own button beside the battery.
const TABS: [(&str, Screen); 3] = [("Home", Screen::Home), ("Recently Played", Screen::Recent), ("Library", Screen::Library)];

pub fn show(state: &mut State, ui: &mut Ui, layout: Layout, model: &mut Model, commands: &mut Vec<Cmd>) {
    let row = layout.header_row();
    let logo = logo(state, ui, row, layout.text);
    running_game(ui, row, logo + 28.0 * layout.text, layout.text, model, commands);
    tabs(state, ui, row, layout.text, model);
    status(state, ui, row, layout.text, model);
}

/// Returns its right edge.
fn logo(state: &mut State, ui: &Ui, row: Rect, k: f32) -> f32 {
    if state.logo.is_none() {
        // 80 rows is twice the size it is shown at.
        state.logo = artwork_cache::decode(&asset("logo-with-name.png")).map(|image| {
            let small = image.resize(2000, 80, image::imageops::FilterType::CatmullRom).into_rgba8();
            ui.ctx().load_texture("logo", artwork_cache::to_color_image(small), egui::TextureOptions::LINEAR)
        });
    }
    let Some(logo) = &state.logo else { return row.left() };
    let size = logo.size_vec2() * (40.0 * k / logo.size_vec2().y);
    let rect = Rect::from_min_size(pos2(row.left(), row.center().y - size.y / 2.0), size);
    ui.painter().image(logo.id(), rect, UNIT, Color32::WHITE);
    rect.right()
}

/// Plain words, with a soft grey pill behind the current page.
fn tabs(state: &mut State, ui: &mut Ui, row: Rect, k: f32, model: &mut Model) {
    let font = fonts::semibold(16.0 * k);
    let padding = 24.0 * k;
    let widths = TABS.map(|(name, _)| text_width(ui.painter(), name, &font) + 2.0 * padding);
    let bar = Rect::from_center_size(row.center(), vec2(widths.iter().sum(), 40.0 * k));

    // The pill slides from page to page. In Settings it waits, unseen, at the end it left from.
    let mut pill = Rect::from_min_max(pos2(bar.right() - widths[2], bar.top()), bar.max);
    let mut x = bar.left();
    for ((_, screen), width) in TABS.into_iter().zip(widths) {
        if state.screen == screen {
            pill = Rect::from_min_size(pos2(x, bar.top()), vec2(width, bar.height()));
        }
        x += width;
    }
    let slide = |id: &str, to: f32| ui.ctx().animate_value_with_time(ui.id().with(id), to, 0.14);
    let pill = Rect::from_x_y_ranges(slide("pill left", pill.left())..=slide("pill right", pill.right()), pill.y_range());
    let shown = ui.ctx().animate_bool_with_time(ui.id().with("pill"), state.screen != Screen::Settings, 0.14);
    ui.painter().rect_filled(pill, pill.height() / 2.0, theme::PILL.gamma_multiply(shown));

    let mut x = bar.left();
    for ((name, screen), width) in TABS.into_iter().zip(widths) {
        let tab = Rect::from_min_size(pos2(x, bar.top()), vec2(width, bar.height()));
        x += width;
        let response = ui.interact(tab, ui.id().with(name), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let color = if state.screen == screen || response.hovered() { theme::TEXT } else { theme::TEXT_SOFT };
        ui.painter().text(tab.center(), Align2::CENTER_CENTER, name, font.clone(), color);
        if response.clicked() {
            state.set_screen(model, screen);
        }
    }
    if state.screen == Screen::Settings {
        return; // there they turn the pages of Settings
    }
    let (previous, next) = (model.label(Action::PreviousTab), model.label(Action::NextTab));
    keycap(ui.painter(), pos2(bar.left() - 12.0 * k - keycap_width(ui.painter(), previous, k), row.center().y), previous, k);
    keycap(ui.painter(), pos2(bar.right() + 12.0 * k, row.center().y), next, k);
}

/// Small bare icons, the clock and the power button, laid out from the right edge inwards.
fn status(state: &mut State, ui: &mut Ui, row: Rect, k: f32, model: &mut Model) {
    let button = Rect::from_center_size(pos2(row.right() - 12.0 * k, row.center().y), egui::Vec2::splat(40.0));
    if glyph_button(ui, "power", button, "\u{E7E8}", 17.0 * k, theme::TEXT, Some(theme::PILL))
        .on_hover_text(format!("Power ({})", model.label(Action::Power)))
        .clicked()
    {
        state.modal = Some(Modal::Power);
    }

    let mut right = button.left() - 8.0 * k;
    let mut put = |text: &str, font: FontId, color: Color32, gap: f32| {
        let rect = ui.painter().text(pos2(right, row.center().y), Align2::RIGHT_CENTER, text, font, color);
        right = rect.left() - gap * k;
        ui.interact(rect.expand(4.0), ui.id().with(("status", text)), Sense::hover())
    };
    let now = chrono::Local::now();
    put(&now.format("%-I:%M %p").to_string(), fonts::semibold(16.0 * k), theme::TEXT, 18.0)
        .on_hover_text(now.format("%A, %-d %B").to_string());
    let (glyph, color, text) = match model.connection {
        Connection::WiFi => ("\u{E701}", theme::TEXT, "Connected by Wi-Fi"),
        Connection::Ethernet => ("\u{E839}", theme::TEXT, "Connected by Ethernet"),
        Connection::Other => ("\u{E774}", theme::TEXT, "Online"),
        Connection::Offline => ("\u{EB5E}", theme::ERROR, "Offline"),
    };
    put(glyph, fonts::icon(16.0 * k), color, 16.0).on_hover_text(text);
    if let Some((controller, battery)) = model.battery() {
        let what = if controller { "Controller" } else { "PC" };
        let hint = if battery.plugged_in {
            format!("{what} battery at {}%, plugged in", battery.percent)
        } else {
            format!("{what} battery at {}%", battery.percent)
        };
        let color = if battery.percent <= 15 && !battery.plugged_in { theme::ERROR } else { theme::TEXT };
        put(&format!("{}%", battery.percent), fonts::semibold(14.0 * k), color, 7.0).on_hover_text(&hint);
        put(battery_glyph(battery), fonts::icon(23.0 * k), color, if controller { 7.0 } else { 16.0 }).on_hover_text(&hint);
        if controller {
            put("\u{E7FC}", fonts::icon(16.0 * k), theme::TEXT, 16.0).on_hover_text(&hint);
        }
    }
    if model.cursor_locked {
        put("\u{E72E}", fonts::icon(15.0 * k), model.theme.accent, 16.0).on_hover_text("Cursor locked (hold both triggers to unlock)");
    }

    let current = state.screen == Screen::Settings;
    let gear = Rect::from_center_size(pos2(right - 14.0 * k, row.center().y), egui::Vec2::splat(40.0 * k));
    if current {
        ui.painter().circle_filled(gear.center(), gear.width() / 2.0, theme::PILL);
    }
    if glyph_button(ui, "settings", gear, "\u{E713}", 18.0 * k, theme::TEXT, Some(theme::PILL))
        .on_hover_text(format!("Settings ({})", model.label(Action::ToggleSettings)))
        .clicked()
        && !current
    {
        state.set_screen(model, Screen::Settings);
    }

    let mut beside = gear.translate(vec2(-42.0 * k, 0.0));
    if model.update_state != UpdateState::Idle {
        if let Some(panel) = update::button(ui, beside, k, model) {
            state.modal = Some(panel);
        }
        beside = beside.translate(vec2(-42.0 * k, 0.0));
    }

    if model.has_discord {
        // Green while in a call, as in Discord itself.
        let (color, hint) = match &model.voice.current {
            Some(call) => (theme::SUCCESS, format!("In {} on Discord", call.channel.name)),
            None => (theme::TEXT, "Discord voice".to_owned()),
        };
        if glyph_button(ui, "discord", beside, "\u{E95B}", 18.0 * k, color, Some(theme::PILL))
            .on_hover_text(if state.screen == Screen::Home { format!("{hint} ({})", model.label(Action::Voice)) } else { hint })
            .clicked()
        {
            state.modal = Some(VoicePanel::open(model));
        }
    }
}

/// Segoe MDL2 has one battery per ten percent.
fn battery_glyph(battery: Battery) -> &'static str {
    const LEVELS: [&str; 11] = [
        "\u{E850}", "\u{E851}", "\u{E852}", "\u{E853}", "\u{E854}", "\u{E855}", "\u{E856}", "\u{E857}", "\u{E858}", "\u{E859}", "\u{E83F}",
    ];
    const CHARGING: [&str; 11] = [
        "\u{E85A}", "\u{E85B}", "\u{E85C}", "\u{E85D}", "\u{E85E}", "\u{E85F}", "\u{E860}", "\u{E861}", "\u{E862}", "\u{E83E}", "\u{EA93}",
    ];
    let table = if battery.plugged_in { &CHARGING } else { &LEVELS };
    table[(battery.percent.min(100) / 10) as usize]
}

/// Resume and Close for a game left running in the background.
fn running_game(ui: &mut Ui, row: Rect, left: f32, k: f32, model: &Model, commands: &mut Vec<Cmd>) {
    let Some(title) = &model.running_title else { return };
    // Beside the logo, or under the pages when they need that room.
    let fits = left + 225.0 * k < row.center().x - 330.0 * k;
    let at = if fits { pos2(left, row.center().y) } else { pos2(row.center().x - 105.0 * k, row.center().y + 44.0 * k) };
    let mut left = at.x;
    for (id, text, fill, ink, command) in [
        ("resume", "Resume game", theme::TEXT, theme::ON_ACCENT, Cmd::ResumeGame),
        ("close", "Close", theme::PILL, theme::TEXT, Cmd::QuitGame),
    ] {
        let font = fonts::semibold(14.0 * k);
        let rect = Rect::from_min_size(pos2(left, at.y - 18.0 * k), vec2(text_width(ui.painter(), text, &font) + 32.0 * k, 36.0 * k));
        left = rect.right() + 8.0 * k;
        let response = ui.interact(rect, ui.id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let fill = if response.hovered() { fill.gamma_multiply(0.85) } else { fill };
        ui.painter().rect_filled(rect, rect.height() / 2.0, fill);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, font, ink);
        if response.on_hover_text(title).clicked() {
            commands.push(command);
        }
    }
}

/// The Library's search box, ending at `right`.
pub fn search_box(state: &mut State, ui: &mut Ui, right: egui::Pos2, k: f32, model: &mut Model) {
    let height = 40.0;
    let expanded = state.search_open || !model.library.search.is_empty();
    let width = ui.ctx().animate_value_with_time(ui.id().with("search width"), if expanded { 300.0 } else { 116.0 * k.max(0.9) }, 0.14);
    let pill = Rect::from_min_max(right - vec2(width, height / 2.0), right + vec2(0.0, height / 2.0));
    ui.painter().rect_filled(pill, height / 2.0, theme::PILL);
    let icon = pos2(pill.left() + 22.0, pill.center().y);
    ui.painter().text(icon, Align2::CENTER_CENTER, "\u{E721}", fonts::icon(15.0), theme::TEXT);
    if !expanded {
        ui.painter().text(icon + vec2(17.0, 0.0), Align2::LEFT_CENTER, "Search", fonts::semibold(15.0), theme::TEXT);
        if ui.interact(pill, ui.id().with("search"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            state.set_search(model, true);
        }
        return;
    }
    let close = Rect::from_center_size(pos2(pill.right() - 22.0, pill.center().y), vec2(32.0, 32.0));
    if glyph_button(ui, "close search", close, "\u{E711}", 12.0, theme::TEXT_SOFT, None).on_hover_text("Close search").clicked() {
        return state.set_search(model, false);
    }
    let field = Rect::from_min_max(pos2(icon.x + 17.0, pill.top() + 4.0), pos2(close.left(), pill.bottom() - 4.0));
    let id = ui.id().with("search box");
    let edit = egui::TextEdit::singleline(&mut model.library.search)
        .id(id)
        .frame(false)
        .hint_text("Game name")
        .font(fonts::regular(15.0))
        .text_color(theme::TEXT)
        .vertical_align(egui::Align::Center);
    let response = ui.put(field, edit);
    state.nav.item(ui, id, field, false);
    if std::mem::take(&mut state.focus_search) || state.nav.confirmed(id) {
        response.request_focus();
        state.nav.focus(id);
    }
    if response.gained_focus() {
        state.search_open = true;
    } else if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        state.search_open = false; // back to the games, still filtered
    }
    if state.search_open && state.nav.shows_focus(id) && !response.has_focus() {
        super::widgets::focus_ring(ui.painter(), pill, height / 2.0, model.theme.accent);
    }
}

/// The on-screen keyboard under the search box, for controllers.
pub fn search_keyboard(state: &mut State, ctx: &egui::Context, layout: Layout, model: &mut Model) {
    const KEY: f32 = 40.0;
    const GAP: f32 = 4.0;
    let size = vec2(10.0 * (KEY + GAP) + 20.0, 4.0 * (KEY + GAP) + 24.0);
    let panel = Rect::from_min_size(pos2(layout.screen.right() - layout.margin - size.x, layout.heading_y() + 32.0), size);
    let area = egui::Area::new("search keyboard".into()).order(egui::Order::Middle).fixed_pos(panel.min);
    area.show(ctx, |ui| {
        ui.allocate_rect(panel, Sense::click());
        super::widgets::card(ui.painter(), panel, 18.0);
        let mut key = |ui: &mut Ui, label: &str, at: egui::Pos2, width: f32| {
            let rect = Rect::from_min_size(at, vec2(width, KEY));
            let id = ui.id().with(label);
            let response = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            state.nav.item(ui, id, rect, false);
            let focused = state.nav.shows_focus(id);
            let border = if focused || response.hovered() { model.theme.accent } else { theme::BORDER };
            let width = if focused { 2.0_f32 } else { 1.0 };
            ui.painter().rect(rect, 6.0, theme::HOVER, Stroke::new(width, border), StrokeKind::Inside);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, fonts::semibold(15.0), theme::TEXT);
            response.clicked() || state.nav.confirmed(id)
        };
        let origin = panel.min + vec2(12.0, 12.0);
        for (line, (letters, indent)) in [("QWERTYUIOP", 0.0), ("ASDFGHJKL", 20.0), ("ZXCVBNM", 60.0)].into_iter().enumerate() {
            for (i, letter) in letters.chars().enumerate() {
                let at = origin + vec2(indent + i as f32 * (KEY + GAP), line as f32 * (KEY + GAP));
                if key(ui, &letter.to_string(), at, KEY) {
                    model.library.search.push(letter);
                }
            }
        }
        let y = 3.0 * (KEY + GAP) + 4.0;
        if key(ui, "Space", origin + vec2(0.0, y), 240.0) {
            model.library.search.push(' ');
        }
        if key(ui, "⌫", origin + vec2(244.0, y), 90.0) {
            model.library.search.pop();
        }
        if key(ui, "Done", origin + vec2(338.0, y), 98.0) {
            state.search_open = false;
        }
    });
}

/// What the buttons do here, along the bottom right.
pub fn hints(state: &State, ui: &Ui, layout: Layout, model: &Model) {
    let (screen, library) = (state.screen, state.screen == Screen::Library);
    let home = screen == Screen::Home;
    let (details, row) = (home && state.details_open, home && !state.details_open);
    let confirm = match screen {
        Screen::Settings => "Select",
        Screen::Home if details => "Select",
        Screen::Home if model.library.at_end => "Open",
        _ if model.running_id.is_some() && model.running_id == model.library.selected => "Resume",
        _ => "Play",
    };
    let pad = model.controller_connected();
    let playing = row && model.now_playing.is_some();
    let about = row && model.settings.game_pages_enabled && !model.library.at_end && model.library.selected.is_some();
    let hints = [
        (pad && model.running_id.is_some(), model.label(Action::Power), "Back to game"),
        (row && state.shows_music_row(model), "▲", "Music apps"),
        (playing, "▲", if model.now_playing.as_ref().is_some_and(|p| p.playing) { "Pause" } else { "Resume" }),
        (playing, model.label(Action::NextTrack), "Next song"),
        (row, model.label(Action::Music), "Music"),
        (row && model.has_discord, model.label(Action::Voice), "Discord"),
        (library, model.label(Action::Menu), "Options"),
        (library && pad, model.label(Action::ToggleSearch), "Search"),
        (library, model.label(Action::Secondary), "Add game"),
        (about, "▼", "About"),
        (screen == Screen::Settings && state.nav.on_adjustable(), "◀▶", "Change"),
        (state.can_go_back(model), model.label(Action::Back), "Back"),
        (true, model.label(Action::Confirm), confirm),
    ];
    let k = layout.text;
    let painter = ui.painter();
    let mut right = layout.screen.right() - layout.margin;
    let y = layout.hints_y();
    for (_, label, text) in hints.into_iter().rev().filter(|(shown, ..)| *shown) {
        right = hint(painter, pos2(right, y), label, text, k) - 24.0 * k;
    }
}

/// A button and what it does, ending at `right`. Returns where it starts.
pub fn hint(painter: &Painter, right: egui::Pos2, label: &str, text: &str, k: f32) -> f32 {
    let text = painter.text(right, Align2::RIGHT_CENTER, text, fonts::regular(15.0 * k), theme::TEXT_SOFT);
    let cap = text.left() - 8.0 * k - keycap_width(painter, label, k);
    keycap(painter, pos2(cap, right.y), label, k);
    cap
}

pub fn hint_width(painter: &Painter, label: &str, text: &str, k: f32) -> f32 {
    text_width(painter, text, &fonts::regular(15.0 * k)) + 8.0 * k + keycap_width(painter, label, k)
}

pub fn text_width(painter: &Painter, text: &str, font: &FontId) -> f32 {
    painter.layout_no_wrap(text.into(), font.clone(), Color32::WHITE).size().x
}

pub fn keycap_width(painter: &Painter, label: &str, k: f32) -> f32 {
    (text_width(painter, label, &fonts::semibold(12.0 * k)) + 14.0 * k).max(26.0 * k)
}

/// A button name in an outline: a circle for a single letter, a pill for longer ones.
pub fn keycap(painter: &Painter, left_centre: egui::Pos2, label: &str, k: f32) {
    let rect = Rect::from_min_size(left_centre - vec2(0.0, 13.0 * k), vec2(keycap_width(painter, label, k), 26.0 * k));
    painter.rect(rect, 13.0 * k, theme::SHADE, Stroke::new(1.5_f32 * k, theme::TEXT_SOFT), StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, label, fonts::semibold(12.0 * k), theme::TEXT);
}
