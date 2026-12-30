use super::modals::{ColorSlot, Modal};
use super::widgets::{vertical_gradient, ButtonStyle, Kit};
use super::{fonts, Cmd, State};
use crate::model::Model;
use crate::services::theme::{self, parse_hex, PRESETS};
use egui::{pos2, vec2, Align2, Color32, Context, CursorIcon, Id, Order, Rect, Sense, Stroke, StrokeKind, Ui};

const WIDTH: f32 = 460.0;
const TAB_WIDTH: f32 = 130.0;
const TABS: [&str; 8] = ["Library", "Home", "Theme", "Artwork", "Storage", "Sound", "Screen Saver", "Controls"];
const PRIMARY: ButtonStyle = ButtonStyle::Primary;

pub fn show(state: &mut State, ctx: &Context, model: &mut Model, commands: &mut Vec<Cmd>) {
    let t = ctx.animate_bool_with_time_and_easing(Id::new("settings"), state.settings_open, 0.25, egui::emath::easing::cubic_out);
    if t <= 0.0 {
        return;
    }
    let screen = ctx.content_rect();
    let panel = Rect::from_min_size(pos2(screen.right() - WIDTH * t, screen.top()), vec2(WIDTH, screen.height()));
    let area = egui::Area::new(Id::new("settings panel")).order(Order::Middle).fixed_pos(screen.min).constrain(false);
    area.show(ctx, |ui| {
        // Clicking beside the panel closes it.
        if state.settings_open && ui.allocate_rect(screen, Sense::click()).clicked() {
            state.settings_open = false;
        }
        ui.set_opacity(t);
        ui.interact(panel, ui.id().with("body"), Sense::click());
        ui.painter().rect_filled(panel, 0.0, theme::RAISED);
        ui.painter().vline(panel.left(), panel.y_range(), Stroke::new(1.0_f32, theme::BORDER));
        let inner = panel.shrink(24.0);
        ui.painter().text(inner.min, Align2::LEFT_TOP, "Settings", fonts::semibold(20.0), theme::TEXT);
        let top = inner.top() + 47.0;

        for (i, name) in TABS.iter().enumerate() {
            let rect = Rect::from_min_size(pos2(inner.left(), top + i as f32 * 42.0), vec2(TAB_WIDTH, 38.0));
            let id = Id::new(("settings tab", i));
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
            if state.settings_tab == i || response.hovered() {
                ui.painter().rect_filled(rect, 6.0, theme::HOVER);
            }
            if state.nav.shows_focus(id) {
                super::widgets::focus_ring(ui.painter(), rect.shrink(2.0), 5.0, model.theme.accent);
            }
            let color = if state.settings_tab == i { theme::TEXT } else { theme::TEXT_SECONDARY };
            ui.painter().text(rect.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, name, fonts::semibold(13.0), color);
        }

        let page = Rect::from_min_max(pos2(inner.left() + TAB_WIDTH + 20.0, top), pos2(inner.right() + 12.0, panel.bottom()));
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(page));
        let tab = state.settings_tab;
        egui::ScrollArea::vertical().id_salt(("settings page", tab)).auto_shrink(false).show(&mut ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            ui.add_space(4.0); // room for the first focus ring
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.set_width(inner.right() - page.left() - 8.0);
                    let mut page = Page { kit: Kit { nav: &mut state.nav, icons: &mut state.icons, theme: model.theme }, model, commands, open: None };
                    match tab {
                        0 => page.library(ui),
                        1 => page.home(ui),
                        2 => page.theme(ui),
                        3 => page.artwork(ui),
                        4 => page.storage(ui),
                        5 => page.sound(ui),
                        6 => page.screen_saver(ui),
                        _ => page.controls(ui),
                    }
                    if let Some(modal) = page.open {
                        state.modal = Some(modal);
                    }
                    ui.add_space(24.0);
                });
            });
        });
    });
}

fn heading(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(fonts::semibold(16.0)).color(theme::TEXT));
    ui.add_space(12.0);
}

fn action(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(fonts::semibold(13.0)).color(theme::TEXT));
    ui.add_space(3.0);
}

fn description(ui: &mut Ui, text: &str, gap: f32) {
    ui.label(egui::RichText::new(text).font(fonts::regular(11.5)).color(theme::TEXT_MUTED));
    ui.add_space(gap);
}

struct Page<'a> {
    kit: Kit<'a>,
    model: &'a mut Model,
    commands: &'a mut Vec<Cmd>,
    open: Option<Modal>,
}

impl Page<'_> {
    fn library(&mut self, ui: &mut Ui) {
        heading(ui, "Scan & Detect");
        action(ui, "Trusted Sources");
        description(ui, "Looks for games already installed through Steam, Epic, GOG, Ubisoft, EA, Battle.net, and Riot.", 8.0);
        let scanning = self.model.scanning;
        if self.kit.button_sized(ui, if scanning { "Scanning..." } else { "Scan for Games" }, PRIMARY, None, !scanning) {
            self.model.scan_for_games();
        }
        ui.add_space(20.0);

        action(ui, "Everything Else");
        description(ui, "A broader heuristic scan for standalone executables and Xbox/Store apps. Results need your confirmation before they're added.", 8.0);
        action(ui, "Scan Directory");
        scan_directory_row(&mut self.kit, ui, self.model, |_, _| {});
        ui.add_space(8.0);
        self.kit.toggle(ui, "Scan whole drive (finds games installed a few folders deep, e.g. Riot Games\\VALORANT — slower)", 12.0, &mut self.model.recursive_scan);
        ui.add_space(10.0);
        let finding = self.model.finding;
        if self.kit.button_sized(ui, if finding { "Searching..." } else { "Find More Games" }, PRIMARY, None, !finding) {
            self.model.find_more_games();
        }
        ui.add_space(24.0);

        heading(ui, "Manage Games");
        action(ui, "Add Manually");
        description(ui, "Pick an executable directly — useful for anything the scanners above didn't find.", 8.0);
        if self.kit.button(ui, "+ Add Game", PRIMARY) {
            self.model.add_game_with_dialog();
        }
        ui.add_space(20.0);

        action(ui, "Add Music App");
        description(ui, "Shown as a quick-launch icon on Home whenever nothing's currently playing (Spotify, etc.) — launching it starts the app minimized in the background and resumes its last playback.", 8.0);
        let mut remove = None;
        for (i, app) in self.model.settings.music_apps.iter().enumerate() {
            ui.push_id(("music app", i), |ui| {
                ui.horizontal(|ui| {
                    if self.kit.button(ui, "Remove", ButtonStyle::Secondary) {
                        remove = Some(i);
                    }
                    let name = egui::RichText::new(&app.name).font(fonts::regular(13.0)).color(theme::TEXT);
                    ui.add(egui::Label::new(name).truncate());
                });
            });
            ui.add_space(8.0);
        }
        if let Some(i) = remove {
            self.model.settings.music_apps.remove(i);
            self.model.settings_changed();
        }
        if self.kit.button(ui, "+ Add Music App", PRIMARY) {
            self.model.add_music_app_with_dialog();
        }
        ui.add_space(20.0);

        action(ui, "Remove Selected");
        description(ui, "Removes whatever game is currently selected in your library. Only removes it from Cartridge OS — the game itself isn't touched.", 8.0);
        let selected = self.model.library.selected;
        if self.kit.button_sized(ui, "Remove Game", PRIMARY, None, selected.is_some()) {
            self.open = selected.map(|id| Modal::ConfirmRemove { id });
        }
    }

    fn home(&mut self, ui: &mut Ui) {
        heading(ui, "Home Background");
        description(ui, "Each game can have its own Home background — right-click a tile in Library (or press Menu/Options on a controller) for Change Home Background / Search Home Background Online / Revert Home Background. Without one set, Home falls back to that game's own artwork.", 20.0);
        heading(ui, "Home Carousel");
        let mut changed = self.toggle(ui, "Auto-Cycle Games", "Automatically advances the Home screen carousel to the next game every few seconds.", |s| &mut s.home_carousel_auto_cycle_enabled);
        changed |= self.toggle(ui, "Show All Games", "On: every game in your library can appear on Home. Off: only the games checked below.", |s| &mut s.home_show_all_games);
        if changed {
            self.model.settings_changed();
        }
        if !self.model.settings.home_show_all_games {
            let mut flip = None;
            for tile in &self.model.library.games {
                let mut on = tile.game.include_in_home_carousel;
                let id = Id::new(("on home", tile.game.id));
                if self.kit.toggle_with_id(ui, id, &tile.game.title, 13.0, &mut on) {
                    flip = Some((tile.game.id, on));
                }
                ui.add_space(8.0);
            }
            if let Some((id, on)) = flip {
                self.model.set_on_home(id, on);
            }
        }
    }

    fn theme(&mut self, ui: &mut Ui) {
        heading(ui, "Accent Color");
        description(ui, "Colors the primary buttons, selection highlights, and background gradients throughout the app.", 14.0);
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

        action(ui, "Custom");
        description(ui, "Pick your own gradient start and end colors.", 8.0);
        ui.horizontal(|ui| {
            for (slot, label) in [(ColorSlot::Start, "Start"), (ColorSlot::End, "End")] {
                let hex = slot.get(&self.model.settings).clone();
                let (rect, _) = ui.allocate_exact_size(vec2(60.0, 34.0), Sense::hover());
                let (_, clicked) = self.kit.interact(ui, ui.id().with(label), rect, 6.0);
                let fill = parse_hex(&hex).unwrap_or(Color32::GRAY);
                ui.painter().rect(rect, 6.0, fill, Stroke::new(1.0_f32, theme::BORDER), StrokeKind::Inside);
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, fonts::regular(11.0), theme::ON_ACCENT);
                if clicked {
                    self.open = Some(Modal::color_picker(slot, &hex));
                }
            }
        });
        ui.add_space(16.0);
        if self.kit.button(ui, "Reset to Default", PRIMARY) {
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
        let link = egui::RichText::new(url.trim_start_matches("https://").trim_start_matches("www.")).font(fonts::regular(11.5)).color(self.kit.theme.accent);
        if ui.add(egui::Label::new(link).sense(Sense::click())).on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.model.open_url(url);
        }
        ui.add_space(8.0);
        let mut text = field(&mut self.model.settings).clone().unwrap_or_default();
        let width = ui.available_width() - 118.0;
        ui.horizontal(|ui| {
            let mut changed = self.kit.text_field(ui, name, &mut text, width).changed();
            if ui.push_id(name, |ui| self.kit.button(ui, "Use Default", PRIMARY)).inner {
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
        action(ui, "Drive to Display");
        description(ui, "Which drive's storage the Recently Played screen shows — useful if your games live on a different drive than Windows.", 8.0);
        let current = self.model.storage_drive();
        let selected = self.model.drives.iter().position(|d| *d == current);
        if let Some(i) = self.kit.combo(ui, "drive", &self.model.drives, selected, 160.0) {
            self.model.settings.storage_drive_letter = Some(self.model.drives[i].clone());
            self.model.settings_changed();
            self.model.refresh_storage();
        }
    }

    fn sound(&mut self, ui: &mut Ui) {
        heading(ui, "Sound");
        let mut changed = self.toggle(ui, "Navigation Sound", "The blip sound when moving between tiles.", |s| &mut s.navigation_sound_enabled);
        changed |= self.toggle(ui, "Confirm Sound", "The sound when confirming a selection.", |s| &mut s.confirm_sound_enabled);
        changed |= self.toggle(ui, "Tab Switch Sound", "The sound when switching between Home, Recently Played, and Library.", |s| &mut s.tab_switch_sound_enabled);
        if changed {
            self.model.settings_changed();
        }
    }

    fn toggle(&mut self, ui: &mut Ui, name: &str, about: &str, field: fn(&mut cartridge_core::AppSettings) -> &mut bool) -> bool {
        let changed = self.kit.toggle(ui, name, 14.0, field(&mut self.model.settings));
        ui.add_space(6.0);
        if !about.is_empty() {
            description(ui, about, 14.0);
        }
        changed
    }

    fn screen_saver(&mut self, ui: &mut Ui) {
        const MINUTES: [u32; 6] = [1, 2, 5, 10, 15, 30];
        heading(ui, "Screen Saver");
        let mut changed = self.toggle(ui, "Enabled", "", |s| &mut s.screen_saver_enabled);
        ui.add_space(10.0);
        action(ui, "Start After");
        description(ui, "How long the PC needs to be idle (keyboard, mouse, and controller) before the screen saver takes over.", 8.0);
        let options = MINUTES.map(|m| format!("{m} minute{}", if m == 1 { "" } else { "s" }));
        let selected = MINUTES.iter().position(|&m| m == self.model.settings.screen_saver_inactivity_minutes);
        if let Some(i) = self.kit.combo(ui, "idle minutes", &options, selected, 140.0) {
            self.model.settings.screen_saver_inactivity_minutes = MINUTES[i];
            changed = true;
        }
        ui.add_space(16.0);
        action(ui, "Volume");
        changed |= self.kit.slider(ui, "volume", &mut self.model.settings.screen_saver_volume, 0.0..=1.0, 0.1, 200.0);
        ui.add_space(16.0);
        if changed {
            self.model.settings_changed();
        }
        self.folder(ui, "Images", "Uses the built-in photos by default. Point at your own folder to use only those instead.", "Choose a folder of images", |s| &mut s.screen_saver_images_folder);
        self.folder(ui, "Music", "Uses the built-in tracks by default. Point at your own folder to use only those instead.", "Choose a folder of music", |s| &mut s.screen_saver_music_folder);
        if self.kit.button(ui, "Preview Now", PRIMARY) {
            self.commands.push(Cmd::PreviewScreenSaver);
        }
    }

    fn folder(&mut self, ui: &mut Ui, name: &str, about: &str, prompt: &'static str, field: fn(&mut cartridge_core::AppSettings) -> &mut Option<String>) {
        action(ui, name);
        description(ui, about, 4.0);
        let current = field(&mut self.model.settings).clone();
        let shown = egui::RichText::new(current.as_deref().unwrap_or("Default")).font(fonts::regular(11.0)).color(theme::TEXT_SECONDARY);
        ui.label(shown);
        ui.add_space(6.0);
        ui.push_id(name, |ui| {
            ui.horizontal(|ui| {
                if self.kit.button(ui, "Browse...", PRIMARY) {
                    self.model.pick_folder(prompt, move |app, folder| {
                        *field(&mut app.model.settings) = Some(folder.to_string_lossy().into_owned());
                        app.model.settings_changed();
                    });
                }
                if self.kit.button(ui, "Use Default", PRIMARY) && current.is_some() {
                    *field(&mut self.model.settings) = None;
                    self.model.settings_changed();
                }
            });
        });
        ui.add_space(16.0);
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

/// The folder list with its Browse button, shared with the scan results dialog. Picking either way makes
/// it the current scan folder, then calls `changed`.
pub fn scan_directory_row(
    kit: &mut Kit,
    ui: &mut Ui,
    model: &mut Model,
    changed: impl Fn(&mut crate::app::App, &str) + Send + 'static,
) -> Option<String> {
    let mut picked = None;
    let width = ui.available_width() - 104.0;
    ui.horizontal_top(|ui| {
        let options = model.settings.scan_directories.clone();
        let selected = options.iter().position(|d| Some(d) == model.scan_directory.as_ref());
        ui.vertical(|ui| {
            if let Some(i) = kit.combo(ui, "scan directory", &options, selected, width) {
                model.scan_directory = Some(options[i].clone());
                picked = Some(options[i].clone());
            }
        });
        if kit.button(ui, "Browse...", PRIMARY) {
            model.pick_folder("Choose a folder to scan", move |app, folder| {
                let folder = folder.to_string_lossy().into_owned();
                app.model.add_scan_directory(&folder);
                changed(app, &folder);
            });
        }
    });
    picked
}

type Rows = &'static [(&'static str, &'static str)];

const CONTROLS: [(&str, Rows); 3] = [
    ("Everywhere", &[
        ("D-Pad / Left Stick", "Move the selection"),
        ("A / ✕", "Confirm — launch the selected game, or activate whatever's focused in a menu"),
        ("B / ○", "Back — closes whatever's open on top (Settings, then Search)"),
        ("Y / △", "Add Game (opens the file picker)"),
        ("X / □", "Search — Library screen only"),
        ("Menu (☰) / Options", "Opens the selected game's options (Change Wallpaper / Delete Game) — Library screen only"),
        ("View / Share", "Opens/closes this Settings panel"),
        ("LB / L1 and RB / R1", "Switch between Home, Recently Played, and Library"),
        ("Guide / PS button", "Toggles the in-game overlay while a game is running, opens the Power menu otherwise"),
        ("Right Stick / Right Trigger", "Moves the mouse cursor / clicks, for anything not reachable with the D-Pad"),
        ("Left Trigger + Right Trigger (held together)", "Locks/unlocks the stick-driven cursor — handy if a worn stick drifts and drags the cursor around"),
    ]),
    ("Keyboard / Window", &[
        ("Win + Shift + Left / Right", "Moves Cartridge OS to the other monitor, on a multi-monitor setup"),
    ]),
    ("Testing the overlay", &[
        ("", "The overlay only exists while a game launched from here is actually running — there's nothing to open from the launcher itself. Launch any game, then press Guide/PS (or Ctrl+Shift+O on keyboard) to bring it up over the game; press it again, or B/○, to close it."),
    ]),
];
