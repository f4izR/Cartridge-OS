//! The launcher window's contents: which screen, panel or dialog is up, and what input does to it.

pub mod background;
pub mod covers;
pub mod fonts;
pub mod header;
pub mod home;
pub mod icons;
pub mod launching;
pub mod library;
pub mod logo;
pub mod modals;
pub mod music;
pub mod nav;
pub mod overlay;
pub mod recent;
pub mod saver;
pub mod settings;
pub mod splash;
pub mod toasts;
pub mod update;
pub mod voice;
pub mod widgets;

use crate::input::Action;
use crate::model::{position, Model};
use crate::platform::icon;
use crate::services::{artwork_cache, theme};
use background::Background;
use egui::{Context, Pos2, Rect, TextureHandle, TextureId, TextureOptions, Vec2};
use icons::Icons;
use modals::{Modal, Outcome};
use music::MusicPanel;
use nav::{Dir, Nav};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use voice::VoicePanel;
use widgets::Kit;

/// Everything on the main screens is designed for this width and shrinks on smaller windows.
const REFERENCE_WIDTH: f32 = 1920.0;
/// Below this height the main screens shrink too.
const REFERENCE_HEIGHT: f32 = 860.0;
const MIN_SCALE: f32 = 0.55;
/// Text stays readable where the pictures get smaller than this.
const MIN_TEXT_SCALE: f32 = 0.78;
/// Holding a direction must not outrun the carousel's slide animation.
const CAROUSEL_THROTTLE: Duration = Duration::from_millis(220);

// Focus layers, bottom to top.
const LAYER_SCREEN: u64 = 0;
const LAYER_SEARCH: u64 = 1;
const LAYER_SETTINGS: u64 = 2;
const LAYER_MODAL: u64 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Home,
    Recent,
    Library,
    Settings,
}

impl Screen {
    pub const ALL: [Self; 4] = [Self::Home, Self::Recent, Self::Library, Self::Settings];

    fn step(self, by: isize) -> Self {
        Self::ALL[(self as isize + by).rem_euclid(Self::ALL.len() as isize) as usize]
    }
}

/// The measurements every page shares, so their edges line up.
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub screen: Rect,
    /// For pictures.
    pub scale: f32,
    /// For text over artwork.
    pub text: f32,
    /// Empty space left and right of everything.
    pub margin: f32,
}

impl Layout {
    fn new(screen: Rect) -> Self {
        let scale = (screen.width() / REFERENCE_WIDTH).min(screen.height() / REFERENCE_HEIGHT).clamp(MIN_SCALE, 1.0);
        Self { screen, scale, text: scale.max(MIN_TEXT_SCALE), margin: 76.0 * scale }
    }

    fn header_row(&self) -> Rect {
        let y = self.screen.top() + 58.0 * self.text;
        self.columns(y - 22.0 * self.text, y + 22.0 * self.text)
    }

    /// The middle of the line a page's title sits on.
    fn heading_y(&self) -> f32 {
        self.screen.top() + 136.0 * self.text
    }

    /// The part of a page under its title.
    fn body(&self) -> Rect {
        self.columns(self.heading_y() + 40.0 * self.text, self.screen.bottom() - 96.0 * self.text)
    }

    fn hints_y(&self) -> f32 {
        self.screen.bottom() - 54.0 * self.text
    }

    fn columns(&self, top: f32, bottom: f32) -> Rect {
        Rect::from_x_y_ranges(self.screen.left() + self.margin..=self.screen.right() - self.margin, top..=bottom)
    }
}

/// What only the app can do for the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    LaunchSelected,
    ResumeGame,
    QuitGame,
    CloseWindow,
    Minimize,
    ExitApp,
    RestartToUpdate,
    ReturnToLauncher,
    PreviewScreenSaver,
}

struct Artwork {
    path: Option<String>,
    texture: Option<TextureHandle>,
}

pub struct State {
    pub screen: Screen,
    /// Where Settings was opened from, for going back.
    before_settings: Screen,
    pub settings_tab: usize,
    pub search_open: bool,
    /// The search box should grab the keyboard on the next frame.
    focus_search: bool,
    nav: Nav,
    icons: Icons,
    modal: Option<Modal>,
    art: HashMap<i64, Artwork>,
    app_icons: HashMap<String, Option<TextureHandle>>,
    playing_icon: Option<(String, Option<TextureHandle>)>,
    playing_cover: Option<(u64, Option<TextureHandle>)>,
    logo: Option<TextureHandle>,
    background: Background,
    carousel: home::CarouselView,
    cycle_started: Instant,
    last_carousel_step: Option<Instant>,
    selected_music: usize,
    /// Confirm starts the highlighted music app instead of the game.
    music_focused: bool,
    library_columns: usize,
    recent_columns: usize,
    scroll_to_selection: bool,
    /// Where the selected library tile was last drawn, for its options menu.
    selected_rect: Option<Rect>,
}

impl State {
    pub fn new() -> Self {
        Self {
            screen: Screen::Home,
            before_settings: Screen::Home,
            settings_tab: 0,
            search_open: false,
            focus_search: false,
            nav: Nav::default(),
            icons: Icons::default(),
            modal: None,
            art: HashMap::new(),
            app_icons: HashMap::new(),
            playing_icon: None,
            playing_cover: None,
            logo: None,
            background: Background::default(),
            carousel: home::CarouselView::default(),
            cycle_started: Instant::now(),
            last_carousel_step: None,
            selected_music: 0,
            music_focused: false,
            library_columns: 1,
            recent_columns: 4,
            scroll_to_selection: true,
            selected_rect: None,
        }
    }

    pub fn has_modal(&self) -> bool {
        self.modal.is_some()
    }

    pub fn modal_mut(&mut self) -> Option<&mut Modal> {
        self.modal.as_mut()
    }

    pub fn open_modal(&mut self, modal: Modal) {
        self.modal = Some(modal);
    }

    pub fn set_screen(&mut self, model: &mut Model, screen: Screen) {
        if self.screen == screen {
            return;
        }
        if screen == Screen::Settings {
            self.before_settings = self.screen;
        }
        self.screen = screen;
        self.scroll_to_selection = true;
        if screen != Screen::Library {
            self.set_search(model, false);
        }
        self.reset_cycle();
        model.tab_sound();
    }

    /// Whether Back does anything here.
    pub fn can_go_back(&self, model: &Model) -> bool {
        self.screen == Screen::Settings || self.search_open || !model.library.search.is_empty()
    }

    fn set_search(&mut self, model: &mut Model, open: bool) {
        self.search_open = open;
        self.focus_search = open;
        if !open {
            model.library.search.clear();
        }
    }

    fn reset_cycle(&mut self) {
        self.cycle_started = Instant::now();
    }

    fn layer(&self) -> u64 {
        match &self.modal {
            Some(modal) => LAYER_MODAL + modal.layer(),
            None if self.screen == Screen::Settings => LAYER_SETTINGS,
            None if self.search_open => LAYER_SEARCH,
            None => LAYER_SCREEN,
        }
    }

    // --- Input ---

    /// Buttons and keys. Confirm and Back act on whatever is on top.
    pub fn handle(&mut self, ctx: &Context, model: &mut Model, action: Action) -> Vec<Cmd> {
        let mut commands = Vec::new();
        self.nav.keys_used();
        if model.dialog_open {
            return commands;
        }
        let dir = match action {
            Action::Up => Some(Dir::Up),
            Action::Down => Some(Dir::Down),
            Action::Left => Some(Dir::Left),
            Action::Right => Some(Dir::Right),
            _ => None,
        };

        if let Some(modal) = &mut self.modal {
            if modal.handle(action) {
                // The dialog has its own meaning for this one.
            } else if let Some(dir) = dir {
                move_focus(ctx, &mut self.nav, dir);
            } else if action == Action::Confirm {
                self.nav.confirm();
            } else if action == Action::Back || modal.closes_on(action) {
                self.modal = None;
            }
            return commands;
        }

        // Without a controller there are no on-screen keys to walk through: straight on to the games found.
        if self.search_open && dir.is_some() && !model.controller_connected() {
            stop_typing(ctx);
            self.search_open = false;
        }
        match action {
            Action::PreviousTab => self.set_screen(model, self.screen.step(-1)),
            Action::NextTab => self.set_screen(model, self.screen.step(1)),
            Action::Power => self.modal = Some(Modal::Power),
            Action::ToggleSettings if self.screen == Screen::Settings => self.set_screen(model, self.before_settings),
            Action::ToggleSettings => self.set_screen(model, Screen::Settings),
            Action::Voice => self.modal = Some(VoicePanel::open(model)),
            Action::Menu if self.screen == Screen::Home => self.modal = Some(VoicePanel::open(model)),
            Action::Music => self.modal = Some(MusicPanel::open(model)),
            Action::ToggleSearch if self.screen == Screen::Home => self.modal = Some(MusicPanel::open(model)),
            Action::ToggleSearch if self.screen == Screen::Library => self.set_search(model, !self.search_open),
            Action::Back if self.screen == Screen::Settings => {
                stop_typing(ctx);
                self.set_screen(model, self.before_settings);
            }
            Action::Back => self.set_search(model, false),
            _ if self.screen == Screen::Settings || self.search_open => match dir {
                Some(dir) => move_focus(ctx, &mut self.nav, dir),
                None if action == Action::Confirm => self.nav.confirm(),
                None => {}
            },
            _ => self.handle_on_screen(model, action, dir, &mut commands),
        }
        commands
    }

    /// Moving between games and starting them.
    fn handle_on_screen(&mut self, model: &mut Model, action: Action, dir: Option<Dir>, commands: &mut Vec<Cmd>) {
        if let Some(dir) = dir {
            match self.screen {
                Screen::Library => self.move_in_library(model, dir),
                Screen::Recent => self.move_in_recent(model, dir),
                Screen::Home => self.move_on_home(model, dir),
                Screen::Settings => {}
            }
        }
        match action {
            Action::Confirm if self.music_focused && self.shows_music_row(model) => {
                model.launch_music_app(self.selected_music);
            }
            Action::Confirm => commands.push(Cmd::LaunchSelected),
            Action::Secondary => model.add_game_with_dialog(),
            Action::Menu if self.screen == Screen::Library => {
                if let Some(id) = model.library.selected.filter(|_| !model.library.visible().is_empty()) {
                    self.scroll_to_selection = true;
                    self.modal = Some(Modal::GameMenu { id, at: None });
                }
            }
            _ => {}
        }
    }

    fn shows_music_row(&self, model: &Model) -> bool {
        self.screen == Screen::Home && model.now_playing.is_none() && !model.music_apps().is_empty()
    }

    fn select(&mut self, model: &mut Model, id: i64) {
        if model.library.select(id) {
            model.navigate_sound();
        }
    }

    fn move_in_library(&mut self, model: &mut Model, dir: Dir) {
        let visible = model.library.visible();
        if visible.is_empty() {
            return;
        }
        let next = step_in_grid(position(&visible, model.library.selected), visible.len(), self.library_columns, dir);
        self.select(model, visible[next]);
        self.scroll_to_selection = true;
    }

    fn move_in_recent(&mut self, model: &mut Model, dir: Dir) {
        if let Some(id) = recent::step(&model.library.recent, model.library.selected, self.recent_columns, dir) {
            self.select(model, id);
            self.scroll_to_selection = true;
        }
    }

    fn move_on_home(&mut self, model: &mut Model, dir: Dir) {
        use crate::services::media::MediaCommand;
        match dir {
            Dir::Left | Dir::Right => {
                let now = Instant::now();
                if self.last_carousel_step.is_some_and(|at| now - at < CAROUSEL_THROTTLE) {
                    return;
                }
                self.last_carousel_step = Some(now);
                if model.library.step_home(if dir == Dir::Left { -1 } else { 1 }) {
                    model.navigate_sound();
                }
                self.reset_cycle();
                self.music_focused = false;
            }
            Dir::Up if model.now_playing.is_some() => model.media.send(MediaCommand::TogglePlayPause),
            Dir::Down if model.now_playing.is_some() => model.media.send(MediaCommand::Next),
            Dir::Up | Dir::Down if self.shows_music_row(model) => {
                let count = model.music_apps().len();
                let step = if dir == Dir::Up { count - 1 } else { 1 };
                // The first press only highlights the row, starting at the app it already marks.
                if std::mem::replace(&mut self.music_focused, true) {
                    self.selected_music = (self.selected_music + step) % count;
                }
                model.navigate_sound();
            }
            Dir::Up | Dir::Down => {}
        }
    }

    /// The right stick, for dialogs that use it. False leaves it to the mouse cursor.
    pub fn handle_stick(&mut self, x: f32, y: f32) -> bool {
        self.modal.as_mut().is_some_and(|modal| modal.handle_stick(x, y))
    }

    // --- Pictures ---

    /// The game's tile picture. Asks for it the first time and whenever the artwork changed.
    fn artwork(&mut self, model: &Model, id: i64) -> Option<(TextureId, Vec2)> {
        let path = &model.library.get(id)?.game.artwork_path;
        let entry = self.art.entry(id).or_insert(Artwork { path: None, texture: None });
        if entry.path != *path {
            entry.path = path.clone();
            match path.clone() {
                None => entry.texture = None,
                Some(path) => {
                    let ui = model.ui.clone();
                    model.decoding.run(move || {
                        let Some(image) = artwork_cache::load(path.as_ref(), artwork_cache::TILE_WIDTH) else { return };
                        ui.post(move |app| {
                            let Some((ctx, state)) = app.launcher_ui() else { return };
                            if let Some(entry) = state.art.get_mut(&id).filter(|a| a.path.as_ref() == Some(&path)) {
                                let options = TextureOptions {
                                    mipmap_mode: Some(egui::TextureFilter::Linear),
                                    ..TextureOptions::LINEAR
                                };
                                entry.texture = Some(ctx.load_texture("tile", image, options));
                            }
                        });
                    });
                }
            }
        }
        entry.texture.as_ref().map(|t| (t.id(), t.size_vec2()))
    }

    fn app_icon(&mut self, ctx: &Context, exe: &str) -> Option<TextureId> {
        let icon = self.app_icons.entry(exe.to_owned()).or_insert_with(|| {
            Some(ctx.load_texture("app icon", icon::extract(exe)?, TextureOptions::LINEAR))
        });
        icon.as_ref().map(TextureHandle::id)
    }

    fn playing_icon(&mut self, ctx: &Context, model: &mut Model) -> Option<TextureId> {
        let app = &model.now_playing.as_ref()?.app;
        if self.playing_icon.as_ref().map(|(a, _)| a) != Some(app) {
            let texture = model.now_playing_icon.clone().map(|i| ctx.load_texture("playing", i, TextureOptions::LINEAR));
            self.playing_icon = Some((app.clone(), texture));
        }
        self.playing_icon.as_ref()?.1.as_ref().map(TextureHandle::id)
    }

    fn playing_cover(&mut self, ctx: &Context, model: &Model) -> Option<TextureId> {
        let (version, cover) = &model.now_playing_cover;
        if self.playing_cover.as_ref().map(|(v, _)| v) != Some(version) {
            let texture = cover.clone().map(|c| ctx.load_texture("cover", c, TextureOptions::LINEAR));
            self.playing_cover = Some((*version, texture));
        }
        self.playing_cover.as_ref()?.1.as_ref().map(TextureHandle::id)
    }

    // --- Drawing ---

    pub fn show(&mut self, ctx: &Context, model: &mut Model) -> Vec<Cmd> {
        let mut commands = Vec::new();
        let layout = Layout::new(ctx.content_rect());
        if ctx.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_pressed()) {
            self.nav.mouse_used();
        }
        self.nav.begin(self.layer());

        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BACKGROUND)).show(ctx, |ui| {
            self.nav.enter(LAYER_SEARCH);
            let fade = |screen: Screen| {
                ctx.animate_bool_with_time(egui::Id::new(("screen", screen as u8)), self.screen == screen, 0.25)
            };
            let alphas = Screen::ALL.map(fade);
            let alpha = alphas[self.screen as usize];
            // The selected game's artwork stays behind every page; the ones full of things dim it.
            self.background.show(ui, layout.screen, model);
            let dim = ctx.animate_bool_with_time(egui::Id::new("dim"), self.screen != Screen::Home, 0.25);
            ui.painter().rect_filled(layout.screen, 0.0, theme::BACKGROUND.gamma_multiply(0.9 * dim));
            {
                let mut ui = child(ui, layout.screen, alpha);
                match self.screen {
                    Screen::Home => home::show(self, &mut ui, model, layout, &mut commands),
                    Screen::Recent => recent::show(self, &mut ui, model, layout, &mut commands),
                    Screen::Library => library::show(self, &mut ui, model, layout, &mut commands),
                    Screen::Settings => {
                        self.nav.enter(LAYER_SETTINGS);
                        settings::show(self, &mut ui, model, layout, &mut commands);
                    }
                }
            }
            header::show(self, ui, layout, model, &mut commands);
            header::hints(self, ui, layout, model);
        });
        if self.search_open && model.controller_connected() {
            header::search_keyboard(self, ctx, layout, model);
        }

        if model.update_prompt && self.modal.is_none() && model.running_title.is_none() {
            model.update_prompt = false;
            self.modal = Some(Modal::Update);
        }
        if let Some(mut modal) = self.modal.take() {
            let cover = self.playing_cover(ctx, model);
            self.nav.enter(LAYER_MODAL + modal.layer());
            let mut kit = Kit { nav: &mut self.nav, icons: &mut self.icons, theme: model.theme, text: 14.0 };
            let outcome = modal.show(ctx, &mut kit, model, self.selected_rect, cover, &mut commands);
            match outcome {
                Outcome::Keep => self.modal = Some(modal),
                Outcome::Close => {}
                Outcome::Replace(next) => {
                    self.modal = Some(next);
                    ctx.request_repaint();
                }
            }
        }
        toasts::show(ctx, layout, model);
        self.nav.end();
        commands
    }
}

fn move_focus(ctx: &Context, nav: &mut Nav, dir: Dir) {
    stop_typing(ctx);
    nav.go(dir);
}

fn stop_typing(ctx: &Context) {
    if let Some(id) = ctx.memory(|m| m.focused()) {
        ctx.memory_mut(|m| m.surrender_focus(id));
    }
}

fn child(ui: &mut egui::Ui, rect: Rect, alpha: f32) -> egui::Ui {
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.set_clip_rect(rect);
    child.set_opacity(alpha);
    child
}

/// The title of a page, and something quieter after it.
fn page_heading(ui: &egui::Ui, layout: Layout, title: &str, note: &str) {
    let at = egui::pos2(layout.screen.left() + layout.margin, layout.heading_y());
    text_run(ui.painter(), at, &[
        (title, fonts::semibold(30.0 * layout.text), theme::TEXT),
        ("   ", fonts::regular(16.0), theme::TEXT),
        (note, fonts::regular(18.0 * layout.text), theme::TEXT_SOFT),
    ]);
}

/// Lets a scrolling page dissolve into the hints instead of being cut off.
fn fade_out(ui: &egui::Ui, layout: Layout) {
    let bottom = layout.body().bottom();
    let band = Rect::from_x_y_ranges(ui.max_rect().x_range(), bottom - 40.0 * layout.text..=bottom + 4.0);
    ui.painter().add(widgets::vertical_gradient(band, egui::Color32::TRANSPARENT, theme::BACKGROUND.gamma_multiply(0.95)));
}

/// Where a direction leads in a left-to-right, top-to-bottom grid. Stops at the edges.
fn step_in_grid(index: usize, count: usize, columns: usize, dir: Dir) -> usize {
    let columns = columns.max(1);
    match dir {
        Dir::Left => index.saturating_sub(1),
        Dir::Right => index + 1,
        Dir::Up => index.saturating_sub(columns),
        Dir::Down => index + columns,
    }
    .min(count - 1)
}

/// Lays text pieces of different fonts side by side, centred vertically on `at`. Returns the end position.
fn text_run(painter: &egui::Painter, at: Pos2, pieces: &[(&str, egui::FontId, egui::Color32)]) -> Pos2 {
    pieces.iter().fold(at, |at, (text, font, color)| {
        painter.text(at, egui::Align2::LEFT_CENTER, text, font.clone(), *color).right_center()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_steps_stop_at_the_edges() {
        assert_eq!(step_in_grid(0, 7, 3, Dir::Left), 0);
        assert_eq!(step_in_grid(2, 7, 3, Dir::Right), 3);
        assert_eq!(step_in_grid(1, 7, 3, Dir::Up), 0);
        assert_eq!(step_in_grid(5, 7, 3, Dir::Down), 6);
        assert_eq!(step_in_grid(6, 7, 0, Dir::Right), 6);
    }

    #[test]
    fn tabs_wrap() {
        assert_eq!(Screen::Home.step(-1), Screen::Settings);
        assert_eq!(Screen::Library.step(1), Screen::Settings);
        assert_eq!(Screen::Settings.step(1), Screen::Home);
    }
}
