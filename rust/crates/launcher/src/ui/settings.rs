use super::modals::{ColorSlot, Modal};
use super::tour::Tour;
use super::widgets::{appear, vertical_gradient, ButtonStyle, Kit};
use super::{fade_out, fonts, page_heading, Cmd, Layout, State};
use crate::model::Model;
use crate::platform::startup;
use crate::services::spotify::{self, Status, DASHBOARD, REDIRECT};
use crate::services::cleanup;
use crate::services::connectivity::Connection;
use crate::services::theme::{self, parse_hex, PRESETS};
use egui::{pos2, vec2, Align2, Color32, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui};
use std::time::Instant;

const LIST_WIDTH: f32 = 240.0;
const TAB_HEIGHT: f32 = 44.0;
/// Longer lines than this are hard to read.
const PAGE_WIDTH: f32 = 640.0;
const RING: f32 = 6.0;
/// Where these pages are in the list.
pub const MUSIC: usize = 3;
const STORAGE: usize = 6;
const TABS: [(&str, &str); 10] = [
    ("\u{E713}", "General"),
    ("\u{E8F1}", "Library"),
    ("\u{E80F}", "Home"),
    ("\u{E8D6}", "Music"),
    ("\u{E790}", "Theme"),
    ("\u{E8B9}", "Artwork"),
    ("\u{EDA2}", "Storage"),
    ("\u{E767}", "Sound"),
    ("\u{E7F4}", "Screen Saver"),
    ("\u{E7FC}", "Controls"),
];

/// What is being typed into the text boxes.
#[derive(Default)]
pub struct Form {
    client_id: String,
    playlist: String,
}

/// The page before or after this one. Stops at both ends.
pub fn step(tab: usize, by: isize) -> usize {
    tab.saturating_add_signed(by).min(TABS.len() - 1)
}

pub fn tab_id(tab: usize) -> Id {
    Id::new(("settings tab", tab))
}

pub fn show(state: &mut State, ui: &mut Ui, model: &mut Model, layout: Layout, commands: &mut Vec<Cmd>) {
    page_heading(ui, layout, "Settings", "");
    let body = layout.body();
    let list = Rect::from_min_size(body.min - vec2(16.0, 0.0), vec2(LIST_WIDTH, body.height()));

    // The pill slides to the current page.
    let radius = TAB_HEIGHT / 2.0;
    let place = |i: f32| Rect::from_min_size(list.min + vec2(0.0, i * (TAB_HEIGHT + 4.0)), vec2(LIST_WIDTH, TAB_HEIGHT));
    let at = ui.ctx().animate_value_with_time(Id::new("settings pill"), state.settings_tab as f32, 0.16);
    let (current, home) = (tab_id(state.settings_tab), place(state.settings_tab as f32));
    // Together with the focus ring while that is on its way here.
    let pill = if state.nav.shows_focus(current) { state.nav.ring(ui.ctx(), current, home) } else { place(at) };
    ui.painter().rect_filled(pill, radius, theme::PILL);
    for (i, (glyph, name)) in TABS.iter().enumerate() {
        let rect = place(i as f32);
        let id = tab_id(i);
        let response = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if i == state.settings_tab {
            state.nav.prefer(id);
        }
        let focused = state.nav.item(ui, id, rect, false);
        // Moving along the tabs shows them at once, like the arrow keys do in any tab list.
        if response.clicked() || (focused && state.nav.shows_focus(id)) {
            state.settings_tab = i;
            state.nav.focus(id);
        }
        let current = state.settings_tab == i;
        if state.nav.shows_focus(id) {
            let ring = state.nav.ring(ui.ctx(), id, rect);
            super::widgets::focus_ring(ui.painter(), ring.shrink(2.0), radius - 2.0, model.theme.accent);
        }
        let color = if current || response.hovered() { theme::TEXT } else { theme::TEXT_SOFT };
        ui.painter().text(rect.left_center() + vec2(28.0, 0.0), Align2::CENTER_CENTER, glyph, fonts::icon(17.0), color);
        ui.painter().text(rect.left_center() + vec2(52.0, 0.0), Align2::LEFT_CENTER, name, fonts::semibold(16.0), color);
    }

    let left = list.right() + 72.0 * layout.scale;
    let width = (body.right() - left).min(PAGE_WIDTH);
    // Space around the page keeps the focus rings inside the scrolling part.
    let page = Rect::from_min_max(pos2(left - RING, body.top() - RING), pos2(left + width + 24.0, body.bottom()));
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(page));
    let tab = state.settings_tab;
    if state.settings_shown.0 != tab {
        state.settings_shown = (tab, Instant::now());
        model.tab_sound();
        if tab == STORAGE {
            model.measure_cache();
        }
    }
    egui::ScrollArea::vertical().id_salt(("settings page", tab)).auto_shrink(false).show(&mut ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
        ui.add_space(RING);
        appear(ui, state.settings_shown.1, 0.24);
        ui.horizontal(|ui| {
            ui.add_space(RING);
            ui.vertical(|ui| {
                ui.set_width(width);
                let kit = Kit { nav: &mut state.nav, icons: &mut state.icons, theme: model.theme, text: 15.0 };
                let mut page = Page { kit, model, commands, form: &mut state.settings_form, open: None };
                match tab {
                    0 => page.general(ui),
                    1 => page.library(ui),
                    2 => page.home(ui),
                    MUSIC => page.music(ui),
                    4 => page.theme(ui),
                    5 => page.artwork(ui),
                    STORAGE => page.storage(ui),
                    7 => page.sound(ui),
                    8 => page.screen_saver(ui),
                    _ => page.controls(ui),
                }
                if let Some(modal) = page.open {
                    state.modal = Some(modal);
                }
                ui.add_space(24.0);
            });
        });
    });
    fade_out(&ui, layout);
}

fn heading(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(fonts::semibold(22.0)).color(theme::TEXT));
    ui.add_space(16.0);
}

fn action(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(fonts::semibold(16.0)).color(theme::TEXT));
    ui.add_space(4.0);
}

fn description(ui: &mut Ui, text: &str, gap: f32) {
    ui.label(egui::RichText::new(text).font(fonts::regular(14.5)).color(theme::TEXT_SECONDARY));
    ui.add_space(gap * 1.4);
}

struct Page<'a> {
    kit: Kit<'a>,
    model: &'a mut Model,
    commands: &'a mut Vec<Cmd>,
    form: &'a mut Form,
    open: Option<Modal>,
}

impl Page<'_> {
    fn general(&mut self, ui: &mut Ui) {
        heading(ui, "Startup");
        let mut on = startup::is_on(&self.model.settings);
        if self.kit.switch_row(ui, "Start with Windows", "Opens Cartridge OS by itself when you sign in to Windows.", &mut on) {
            match startup::set(&mut self.model.settings, on) {
                Ok(()) => self.model.settings_changed(),
                Err(error) => self.model.show_error(format!("Couldn't change this: {error}")),
            }
        }
        if self.toggle(ui, "Open with the Home Button", "From the desktop, the Xbox or PS button on your controller opens Cartridge OS.", |s| &mut s.home_button_opens) {
            self.model.settings_changed();
        }
        ui.add_space(16.0);
        heading(ui, "Help");
        if self.kit.action_row(ui, "Welcome Tour", "What the buttons do and where things are.", "", true) {
            self.open = Some(Modal::Tour(Box::new(Tour::new())));
        }
    }

    fn library(&mut self, ui: &mut Ui) {
        heading(ui, "Find Games");
        let scanning = self.model.scanning;
        let about = "Looks for games installed through Steam, Epic, GOG, Ubisoft, EA, Battle.net and Riot.";
        if self.kit.action_row(ui, "Scan for Games", about, if scanning { "Scanning…" } else { "" }, !scanning) {
            self.model.scan_for_games();
        }
        ui.add_space(16.0);

        heading(ui, "Everything Else");
        scan_directory_rows(&mut self.kit, ui, self.model);
        let finding = self.model.finding;
        let about = "Looks there for games without a store, and for Xbox and Store apps. You pick which ones to add.";
        if self.kit.action_row(ui, "Find More Games", about, if finding { "Searching…" } else { "" }, !finding) {
            self.model.find_more_games();
        }
        ui.add_space(16.0);

        heading(ui, "Manage Games");
        if self.kit.action_row(ui, "Add a Game", "Pick its program yourself, for anything that wasn't found.", "", true) {
            self.model.add_game_with_dialog();
        }
        let selected = self.model.library.selected;
        let name = self.model.library.selected().map(|t| t.game.title.clone()).unwrap_or_default();
        let about = "Takes the selected game out of Cartridge OS. The game itself isn't touched.";
        if self.kit.action_row(ui, "Remove a Game", about, &name, selected.is_some()) {
            self.open = selected.map(|id| Modal::ConfirmRemove { id });
        }
    }

    fn music(&mut self, ui: &mut Ui) {
        heading(ui, "Spotify");
        if let Some(error) = &self.model.music.error {
            ui.label(egui::RichText::new(error).font(fonts::regular(14.5)).color(theme::ERROR));
            ui.add_space(12.0);
        }
        match self.model.music.status {
            Status::Connected => {
                if self.kit.action_row(ui, "Connected", "Your playlists and search are in the music panel.", "Disconnect", true) {
                    self.model.spotify.sign_out();
                }
            }
            Status::SigningIn => {
                if self.kit.action_row(ui, "Waiting for Spotify", "Finish signing in in your browser.", "Cancel", true) {
                    self.model.spotify.cancel();
                }
            }
            Status::NotConnected => {
                description(ui, "Play, pause and skip work without this. To see your playlists and search, Spotify needs a free app key of your own. You only do this once, and it needs Spotify Premium.", 10.0);
                if self.kit.action_row(ui, "1.  Open Spotify's Developer Page", "Create an app there, with Web API ticked.", "", true) {
                    self.model.open_url(DASHBOARD);
                }
                if self.kit.action_row(ui, "2.  Copy the Redirect URI", &format!("Give the app this one: {REDIRECT}"), "Copy", true) {
                    ui.ctx().copy_text(REDIRECT.into());
                    self.model.show_status("Copied the Redirect URI.");
                }
                ui.add_space(6.0);
                action(ui, "3.  Paste its Client ID");
                let valid = spotify::is_client_id(&self.form.client_id);
                if self.text_and_button(ui, "client id", |form| &mut form.client_id, "Connect", valid) {
                    self.model.spotify.sign_in(&self.form.client_id);
                }
            }
        }
        ui.add_space(24.0);

        heading(ui, "YouTube Music");
        description(ui, "Add playlists by their link: in YouTube Music, open a playlist, then Share and Copy link. Pick one in the music panel and it plays in YouTube Music, with the account your browser is signed in to. Your Liked Music is always there.", 10.0);
        let adding = self.model.adding_playlist;
        let ready = !adding && !self.form.playlist.trim().is_empty();
        if self.text_and_button(ui, "playlist", |form| &mut form.playlist, if adding { "Adding…" } else { "Add" }, ready)
            && self.model.add_playlist(&self.form.playlist)
        {
            self.form.playlist.clear();
        }
        ui.add_space(8.0);
        let mut remove = None;
        for (i, playlist) in self.model.settings.youtube_playlists.iter().enumerate() {
            if self.kit.action_row_with_id(ui, Id::new(("playlist", &playlist.id)), &playlist.title, "", "Remove", true).1 {
                remove = Some(i);
            }
        }
        if let Some(i) = remove {
            self.model.settings.youtube_playlists.remove(i);
            self.model.settings_changed();
        }
        ui.add_space(16.0);

        heading(ui, "Other Music Apps");
        description(ui, "Shown on Home while nothing is playing. Spotify and YouTube Music are there by themselves when they are installed.", 10.0);
        let mut remove = None;
        for (i, app) in self.model.settings.music_apps.iter().enumerate() {
            if self.kit.action_row_with_id(ui, Id::new(("music app", i)), &app.name, "", "Remove", true).1 {
                remove = Some(i);
            }
        }
        if let Some(i) = remove {
            self.model.settings.music_apps.remove(i);
            self.model.settings_changed();
        }
        if self.kit.action_row(ui, "Add a Music App", "Pick its program.", "", true) {
            self.model.add_music_app_with_dialog();
        }
    }

    /// A text box with its button. True when that was pressed, or Enter while it could be.
    fn text_and_button(&mut self, ui: &mut Ui, name: &str, text: fn(&mut Form) -> &mut String, button: &str, enabled: bool) -> bool {
        let width = ui.available_width() - 126.0;
        ui.horizontal(|ui| {
            let field = self.kit.text_field(ui, name, text(self.form), width);
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let pressed = ui.push_id(name, |ui| self.kit.button_sized(ui, button, ButtonStyle::Primary, Some(114.0), enabled)).inner;
            pressed || (entered && enabled)
        })
        .inner
    }

    fn home(&mut self, ui: &mut Ui) {
        heading(ui, "Home Carousel");
        let mut changed = self.toggle(ui, "Auto-Cycle Games", "Moves on to the next game every few seconds.", |s| &mut s.home_carousel_auto_cycle_enabled);
        changed |= self.toggle(ui, "Show All Games", "Off: only the games you turn on below.", |s| &mut s.home_show_all_games);
        if changed {
            self.model.settings_changed();
        }
        if !self.model.settings.home_show_all_games {
            ui.add_space(16.0);
            heading(ui, "Games on Home");
            let mut flip = None;
            for tile in &self.model.library.games {
                let mut on = tile.game.include_in_home_carousel;
                let id = Id::new(("on home", tile.game.id));
                if self.kit.switch_row_with_id(ui, id, &tile.game.title, "", &mut on) {
                    flip = Some((tile.game.id, on));
                }
            }
            if let Some((id, on)) = flip {
                self.model.set_on_home(id, on);
            }
        }
        ui.add_space(16.0);
        heading(ui, "About a Game");
        let about = "Press Down on a game for its description, your achievements, updates, pictures and trailers. Steam and Wikipedia are asked about a game when you open its page.";
        if self.toggle(ui, "Game Pages", about, |s| &mut s.game_pages_enabled) {
            self.model.settings_changed();
        }
        ui.add_space(16.0);
        heading(ui, "Home Background");
        description(ui, "Each game can have its own. Open the game's options in Library (right-click it, or press Menu or Options on a controller) and choose Change Home Background. Without one, Home shows the game's own artwork.", 10.0);
    }

    fn theme(&mut self, ui: &mut Ui) {
        heading(ui, "Accent Color");
        description(ui, "Colors the selected game, the main buttons, and progress bars.", 14.0);
        action(ui, "Presets");
        ui.add_space(6.0);
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            for (name, start, end) in PRESETS {
                let (rect, _) = ui.allocate_exact_size(vec2(44.0, 30.0), Sense::hover());
                let id = ui.id().with(name);
                let (response, clicked) = self.kit.interact(ui, id, rect, 6.0);
                let (left, right) = rect.split_left_right_at_fraction(0.5);
                let left_corners = egui::CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 };
                let right_corners = egui::CornerRadius { ne: 6, se: 6, nw: 0, sw: 0 };
                ui.painter().rect_filled(left, left_corners, parse_hex(start).unwrap_or_default());
                ui.painter().rect_filled(right, right_corners, parse_hex(end).unwrap_or_default());
                let settings = &self.model.settings;
                if settings.theme_accent_color1.eq_ignore_ascii_case(start) && settings.theme_accent_color2.eq_ignore_ascii_case(end) {
                    ui.painter().rect_stroke(rect.expand(3.0), 8.0, Stroke::new(2.0_f32, theme::TEXT), StrokeKind::Inside);
                }
                if clicked {
                    chosen = Some((start, end));
                }
                response.on_hover_text(name);
            }
        });
        ui.add_space(18.0);

        heading(ui, "Your Own");
        for (slot, label, about) in [(ColorSlot::Start, "First Color", "Rings, buttons and the left side of gradients."), (ColorSlot::End, "Second Color", "The right side of gradients.")] {
            let hex = slot.get(&self.model.settings).clone();
            let id = Id::new(label);
            let (value, clicked) = self.kit.action_row_with_id(ui, id, label, about, "", true);
            let swatch = Rect::from_center_size(value.right_center() - vec2(50.0, 0.0), vec2(52.0, 28.0));
            ui.painter().rect(swatch, 8.0, parse_hex(&hex).unwrap_or(Color32::GRAY), Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
            ui.painter().text(swatch.left_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, hex.to_uppercase(), fonts::regular(14.0), theme::TEXT_SECONDARY);
            if clicked {
                self.open = Some(Modal::color_picker(slot, &hex));
            }
        }
        if self.kit.action_row(ui, "Back to Pink", "The colors Cartridge OS comes with.", "", true) {
            chosen = Some((theme::DEFAULT_ACCENT1, theme::DEFAULT_ACCENT2));
        }
        if let Some((start, end)) = chosen {
            self.model.settings.theme_accent_color1 = start.into();
            self.model.settings.theme_accent_color2 = end.into();
            self.model.settings_changed();
        }
    }

    fn artwork(&mut self, ui: &mut Ui) {
        heading(ui, "Artwork Sources");
        self.api_key(ui, "SteamGridDB API Key", "https://www.steamgriddb.com/profile/preferences/api", |s| &mut s.steam_grid_db_api_key_override);
        self.api_key(ui, "TheGamesDB API Key", "https://forums.thegamesdb.net", |s| &mut s.the_games_db_api_key_override);
    }

    fn api_key(&mut self, ui: &mut Ui, name: &str, url: &str, field: fn(&mut cartridge_core::AppSettings) -> &mut Option<String>) {
        action(ui, name);
        description(ui, "Optional — leave blank to use the built-in key. Get your own free key at", 2.0);
        let link = egui::RichText::new(url.trim_start_matches("https://").trim_start_matches("www.")).font(fonts::regular(14.5)).color(self.kit.theme.accent);
        if ui.add(egui::Label::new(link).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.model.open_url(url);
        }
        ui.add_space(8.0);
        let mut text = field(&mut self.model.settings).clone().unwrap_or_default();
        let width = ui.available_width() - 136.0;
        ui.horizontal(|ui| {
            let mut changed = self.kit.text_field(ui, name, &mut text, width).changed();
            if ui.push_id(name, |ui| self.kit.button(ui, "Use Default", ButtonStyle::Secondary)).inner {
                text.clear();
                changed = true;
            }
            if changed {
                *field(&mut self.model.settings) = Some(text).filter(|t| !t.trim().is_empty());
                self.model.settings_changed();
            }
        });
        ui.add_space(16.0);
    }

    fn storage(&mut self, ui: &mut Ui) {
        heading(ui, "Storage");
        let current = self.model.storage_drive();
        let selected = self.model.drives.iter().position(|d| *d == current);
        let about = "The one Recently Played shows the free space of.";
        if let Some(i) = self.kit.choice_row(ui, "Drive to Show", about, &self.model.drives, selected) {
            self.model.settings.storage_drive_letter = Some(self.model.drives[i].clone());
            self.model.settings_changed();
            self.model.refresh_storage();
        }
        ui.add_space(16.0);

        heading(ui, "Make Room");
        let clearing = self.model.clearing;
        let size = self.model.cache_size.map(cleanup::label).unwrap_or_default();
        // Without a connection the covers would stay away.
        let online = self.model.connection != Connection::Offline;
        let about = if online { "Deletes downloaded pictures, game information and logs. Covers of your games are downloaded again." } else { "Needs the internet, to download the covers of your games again." };
        if self.kit.action_row(ui, "Clear Cache", about, if clearing { "Clearing…" } else { &size }, online && !clearing) {
            self.model.clear_cache();
        }
        if self.kit.action_row(ui, "Open Data Folder", &cartridge_core::paths::data_dir().to_string_lossy(), "", true) {
            self.model.open_data_folder();
        }
        ui.add_space(16.0);

        heading(ui, "Start Over");
        if self.kit.action_row(ui, "Reset Cartridge OS", "Every setting back to its default, signed out, and the cache cleared. Your games and playtime stay.", "", !clearing) {
            self.open = Some(Modal::ConfirmReset);
        }
    }

    fn sound(&mut self, ui: &mut Ui) {
        heading(ui, "Sound");
        let mut changed = self.toggle(ui, "Navigation Sound", "When moving between games, menus and settings.", |s| &mut s.navigation_sound_enabled);
        changed |= self.toggle(ui, "Confirm Sound", "When you choose something.", |s| &mut s.confirm_sound_enabled);
        changed |= self.toggle(ui, "Tab Switch Sound", "When switching between pages.", |s| &mut s.tab_switch_sound_enabled);
        if changed {
            self.model.settings_changed();
        }
    }

    fn toggle(&mut self, ui: &mut Ui, name: &str, about: &str, field: fn(&mut cartridge_core::AppSettings) -> &mut bool) -> bool {
        self.kit.switch_row(ui, name, about, field(&mut self.model.settings))
    }

    fn screen_saver(&mut self, ui: &mut Ui) {
        const MINUTES: [u32; 6] = [1, 2, 5, 10, 15, 30];
        heading(ui, "Screen Saver");
        let about = "Your games' artwork behind a clock, with what you played last and the music that's on.";
        let mut changed = self.toggle(ui, "Screen Saver", about, |s| &mut s.screen_saver_enabled);
        let options = MINUTES.map(|m| format!("{m} minute{}", if m == 1 { "" } else { "s" }));
        let selected = MINUTES.iter().position(|&m| m == self.model.settings.screen_saver_inactivity_minutes);
        if let Some(i) = self.kit.choice_row(ui, "Start After", "How long keyboard, mouse and controller have to rest.", &options, selected) {
            self.model.settings.screen_saver_inactivity_minutes = MINUTES[i];
            changed = true;
        }
        if changed {
            self.model.settings_changed();
        }
        if self.kit.action_row(ui, "Preview Now", "", "", true) {
            self.commands.push(Cmd::PreviewScreenSaver);
        }
    }

    fn controls(&mut self, ui: &mut Ui) {
        for (title, rows) in CONTROLS {
            let top = ui.cursor().top();
            heading(ui, title);
            for (i, (button, meaning)) in rows.iter().enumerate() {
                let start = if i == 0 { top } else { ui.cursor().top() };
                if !button.is_empty() {
                    action(ui, button);
                }
                description(ui, meaning, 10.0);
                // Text only, but the D-pad has to stop here for the page to scroll.
                let rect = Rect::from_min_max(pos2(ui.min_rect().left(), start), pos2(ui.min_rect().right(), ui.cursor().top() - 6.0));
                let id = Id::new((title, i));
                self.kit.nav.item(ui, id, rect, false);
                if self.kit.nav.shows_focus(id) {
                    let bar = Rect::from_min_max(rect.min - vec2(4.0, 0.0), pos2(rect.left() - 2.0, rect.bottom()));
                    ui.painter().add(vertical_gradient(bar, self.kit.theme.accent, self.kit.theme.deep));
                }
            }
            ui.add_space(12.0);
        }
    }
}

/// Where to scan, shared with the scan results dialog.
pub fn scan_directory_rows(kit: &mut Kit, ui: &mut Ui, model: &mut Model) {
    let options = model.settings.scan_directories.clone();
    let selected = options.iter().position(|d| Some(d) == model.scan_directory.as_ref());
    if let Some(i) = kit.choice_row(ui, "Folder", "", &options, selected) {
        model.scan_directory = Some(options[i].clone());
    }
    if kit.action_row(ui, "Another Folder", "Pick one that isn't listed above.", "", true) {
        model.pick_folder("Choose a folder to scan", |app, folder| app.model.add_scan_directory(&folder.to_string_lossy()));
    }
    kit.switch_row(ui, "Search Deeper", "Also finds games a few folders down. Slower.", &mut model.recursive_scan);
}

type Rows = &'static [(&'static str, &'static str)];

const CONTROLS: [(&str, Rows); 3] = [
    ("Everywhere", &[
        ("D-Pad / Left Stick", "Move the selection. Left and Right change a setting that has arrows or a switch"),
        ("A / ✕", "Confirm — launch the selected game, or activate whatever's focused in a menu"),
        ("B / ○", "Back — closes a dialog or the search, goes back to the list of settings, and then leaves Settings"),
        ("Y / △", "Add Game (opens the file picker)"),
        ("X / □", "Opens the music panel on Home, and the search in Library"),
        ("Down and Up on Home", "Opens the page about the selected game and goes back, and pauses the music"),
        ("LT / L2 and RT / R2 on Home", "Jump to the first and the last game"),
        ("Right Stick on Home", "Left and right skip to another song"),
        ("Menu (☰) / Options", "Opens Discord voice on Home, and the selected game's options (Change Wallpaper / Delete Game) in Library"),
        ("View / Share", "Goes to Settings and back"),
        ("LB / L1 and RB / R1", "Switch between Home, Recently Played and Library, or between the pages of Settings"),
        ("Guide / PS button", "In a game, opens the overlay. In Cartridge OS, goes back to the running game, or opens the Power menu without one. On the desktop, opens Cartridge OS"),
        ("Right Stick / Right Trigger", "Everywhere but on Home: moves the mouse cursor / clicks, for anything not reachable with the D-Pad"),
        ("Left Trigger + Right Trigger (held together)", "Locks/unlocks the stick-driven cursor — handy if a worn stick drifts and drags the cursor around"),
    ]),
    ("Keyboard / Window", &[
        ("Q and E", "Switch between Home, Recently Played and Library, or between the pages of Settings"),
        ("Home and End", "Jump to the first and the last game"),
        ("N and P", "The next and the previous song"),
        ("Tab", "Goes to Settings and back"),
        ("M", "Opens and closes the music panel"),
        ("V", "Opens and closes the Discord panel"),
        ("Win + Shift + Left / Right", "Moves Cartridge OS to the other monitor, on a multi-monitor setup"),
    ]),
    ("Testing the overlay", &[
        ("", "The overlay only exists while a game launched from here is actually running — there's nothing to open from the launcher itself. Launch any game, then press Guide/PS (or Ctrl+Shift+O on keyboard) to bring it up over the game; press it again, or B/○, to close it."),
    ]),
];
