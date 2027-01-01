//! The launcher window's contents: which screen, panel or dialog is up, and what input does to it.

pub mod background;
pub mod covers;
pub mod details;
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
pub mod reader;
pub mod recent;
pub mod saver;
pub mod settings;
pub mod splash;
pub mod toasts;
pub mod tour;
pub mod update;
pub mod viewer;
pub mod voice;
pub mod widgets;

use crate::input::Action;
use crate::model::{position, Model, Opening};
use crate::platform::icon;
use crate::services::discord_voice::Call;
use crate::services::media::{service_of, MediaCommand, NowPlaying, Service};
use crate::services::{artwork_cache, theme};
use background::Background;
use covers::Covers;
use details::Details;
use egui::{Context, Pos2, Rect, TextureHandle, TextureId, TextureOptions, Vec2};
use icons::Icons;
use modals::{Modal, Outcome};
use music::{Art, MusicPanel};
use nav::{Dir, Nav};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tour::Tour;
use voice::VoicePanel;
use widgets::{ease_out_cubic, Kit};

/// Everything on the main screens is designed for this width and shrinks on smaller windows.
const REFERENCE_WIDTH: f32 = 1920.0;
/// Below this height the main screens shrink too.
const REFERENCE_HEIGHT: f32 = 860.0;
const MIN_SCALE: f32 = 0.55;
/// Text stays readable where the pictures get smaller than this.
const MIN_TEXT_SCALE: f32 = 0.78;
/// Holding a direction must not outrun the carousel's slide animation.
const CAROUSEL_THROTTLE: Duration = Duration::from_millis(110);
/// How long panels and dialogs take to come and go, in seconds.
const COMING: f32 = 0.28;
const GOING: f32 = 0.18;

// Focus layers, bottom to top.
const LAYER_SCREEN: u64 = 0;
const LAYER_SEARCH: u64 = 1;
const LAYER_SETTINGS: u64 = 2;
const LAYER_DETAILS: u64 = 3;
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

    /// The next page in the header, which has two ends. Settings isn't one of them.
    fn step(self, by: isize) -> Self {
        let last = Self::Library as isize;
        Self::ALL[(self as isize + by).clamp(0, last) as usize]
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
    /// Close the running game, then start this one.
    SwitchGame(i64),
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
    /// The frame it was last drawn in.
    used: u64,
}

/// Covers kept for when they are needed again. Beyond that the ones not seen for a while go, so a library of
/// any size takes the same memory.
const MAX_ART: usize = 48;
const FORGET_AFTER: u64 = 120;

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
    /// Which one was up at the last frame, and since when.
    modal_since: (Option<u64>, Instant),
    /// The one on its way out.
    closing: Option<(Modal, Instant)>,
    art: HashMap<i64, Artwork>,
    frame: u64,
    app_icons: HashMap<String, Option<TextureHandle>>,
    playing_icon: Option<(String, Option<TextureHandle>)>,
    playing_cover: Option<(u64, Option<TextureHandle>)>,
    /// The cover before, while the new one fades in.
    old_cover: Option<TextureHandle>,
    cover_since: Option<Instant>,
    /// The song on Home's card, and since when.
    song: Option<(String, Instant)>,
    /// What Home's cards showed last, for while they fade out.
    last_playing: Option<NowPlaying>,
    last_opening: Option<Opening>,
    last_call: Option<Call>,
    /// Faces on the call card.
    covers: Covers,
    settings_form: settings::Form,
    settings_shown: (usize, Instant),
    logo: Option<TextureHandle>,
    background: Background,
    /// The page about a game on Home. Stays a moment after it was closed, to leave.
    details: Option<Details>,
    details_open: bool,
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
            modal_since: (None, Instant::now()),
            closing: None,
            art: HashMap::new(),
            frame: 0,
            app_icons: HashMap::new(),
            playing_icon: None,
            playing_cover: None,
            old_cover: None,
            cover_since: None,
            song: None,
            last_playing: None,
            last_opening: None,
            last_call: None,
            covers: Covers::default(),
            settings_form: settings::Form::default(),
            settings_shown: (0, Instant::now()),
            logo: None,
            background: Background::default(),
            details: None,
            details_open: false,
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

    fn close_modal(&mut self) {
        self.closing = self.modal.take().map(|modal| (modal, Instant::now()));
    }

    /// For what was found out about a game, if its page is still there.
    pub fn details_of(&mut self, id: i64) -> Option<&mut Details> {
        self.details.as_mut().filter(|d| d.id == id)
    }

    fn open_details(&mut self, model: &Model) {
        let Some(id) = model.library.selected.filter(|_| model.settings.game_pages_enabled && !model.library.at_end) else { return };
        self.details = Some(Details::open(model, id));
        self.details_open = true;
        model.navigate_sound();
    }

    fn close_details(&mut self, model: &Model) {
        self.details_open = false;
        model.navigate_sound();
    }

    /// The row of games has the controller.
    pub fn on_home_row(&self) -> bool {
        self.screen == Screen::Home && self.modal.is_none() && !self.details_open
    }

    /// The music page in Settings.
    fn open_music_settings(&mut self, model: &mut Model) {
        self.settings_tab = settings::MUSIC;
        self.settings_shown = (settings::MUSIC, Instant::now());
        self.set_screen(model, Screen::Settings);
    }

    pub fn set_screen(&mut self, model: &mut Model, screen: Screen) {
        if self.screen == screen {
            return;
        }
        if screen == Screen::Settings {
            self.before_settings = self.screen;
        }
        self.screen = screen;
        self.details_open = false;
        self.scroll_to_selection = true;
        if screen != Screen::Library {
            self.set_search(model, false);
        }
        self.reset_cycle();
        model.tab_sound();
    }

    /// Whether Back does anything here.
    pub fn can_go_back(&self, model: &Model) -> bool {
        self.screen == Screen::Settings || self.details_open || self.search_open || !model.library.search.is_empty()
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
            None if self.details_open => LAYER_DETAILS,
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
                move_focus(ctx, &mut self.nav, model, dir);
            } else if action == Action::Confirm {
                self.nav.confirm();
                model.confirm_sound();
            } else if action == Action::Back || modal.closes_on(action) {
                self.close_modal();
                model.navigate_sound();
            }
            return commands;
        }

        // Without a controller there are no on-screen keys to walk through: straight on to the games found.
        if self.search_open && dir.is_some() && !model.controller_connected() {
            stop_typing(ctx);
            self.search_open = false;
        }
        match action {
            Action::PreviousTab | Action::NextTab => {
                let by = if action == Action::NextTab { 1 } else { -1 };
                if self.screen == Screen::Settings {
                    stop_typing(ctx);
                    self.settings_tab = settings::step(self.settings_tab, by);
                    self.nav.focus(settings::tab_id(self.settings_tab));
                } else {
                    self.set_screen(model, self.screen.step(by));
                }
            }
            Action::First | Action::Last if self.on_home_row() => {
                if model.library.jump_home(action == Action::Last) {
                    model.navigate_sound();
                }
                self.reset_cycle();
            }
            Action::NextTrack if model.now_playing.is_some() => model.control_music(MediaCommand::Next),
            Action::PreviousTrack if model.now_playing.is_some() => model.control_music(MediaCommand::Previous),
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
                // From a page back to the list of pages first, as on a console.
                let tab = settings::tab_id(self.settings_tab);
                if self.nav.is_focused(tab) {
                    self.set_screen(model, self.before_settings);
                } else {
                    self.nav.focus(tab);
                    model.navigate_sound();
                }
            }
            Action::Back if self.details_open => self.close_details(model),
            Action::Back => self.set_search(model, false),
            Action::Up if self.details_open => {
                // Up from the top of the page leads back to the games.
                if self.nav.go(Dir::Up) {
                    model.navigate_sound();
                } else {
                    self.close_details(model);
                }
            }
            _ if self.screen == Screen::Settings || self.search_open || self.details_open => match dir {
                Some(dir) => move_focus(ctx, &mut self.nav, model, dir),
                None if action == Action::Confirm => {
                    self.nav.confirm();
                    model.confirm_sound();
                }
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
                model.confirm_sound();
                self.start_music(model);
            }
            Action::Confirm if self.screen == Screen::Home && model.library.at_end => self.set_screen(model, Screen::Library),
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
        self.screen == Screen::Home && model.now_playing.is_none() && model.opening.is_none() && !model.music_apps().is_empty()
    }

    /// Opens the highlighted music app. YouTube Music can't carry on by itself, so that one asks what to play.
    fn start_music(&mut self, model: &mut Model) {
        let apps = model.music_apps();
        let Some(app) = apps.get(self.selected_music) else { return };
        if service_of(&app.executable_path, &app.name) == Service::YouTubeMusic {
            self.modal = Some(MusicPanel::open_at(model, Service::YouTubeMusic));
        } else {
            model.launch_music_app(self.selected_music);
        }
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
        match dir {
            Dir::Left | Dir::Right if self.music_focused && self.shows_music_row(model) => {
                let last = model.music_apps().len() - 1;
                let next = if dir == Dir::Left { self.selected_music.saturating_sub(1) } else { (self.selected_music + 1).min(last) };
                if std::mem::replace(&mut self.selected_music, next) != next {
                    model.navigate_sound();
                }
            }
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
            Dir::Up if model.now_playing.is_some() => model.control_music(MediaCommand::TogglePlayPause),
            Dir::Up if self.shows_music_row(model) && !self.music_focused => {
                self.music_focused = true;
                model.navigate_sound();
            }
            Dir::Up => {}
            Dir::Down if self.music_focused && self.shows_music_row(model) => {
                self.music_focused = false;
                model.navigate_sound();
            }
            Dir::Down => self.open_details(model),
        }
    }

    /// The right stick, for dialogs that use it. False leaves it to the mouse cursor.
    pub fn handle_stick(&mut self, x: f32, y: f32) -> bool {
        if let Some(modal) = &mut self.modal {
            return modal.handle_stick(x, y);
        }
        if let Some(details) = self.details.as_mut().filter(|_| self.details_open) {
            details.push(y);
            return true;
        }
        false
    }

    pub fn uses_stick(&self) -> bool {
        self.modal.as_ref().map_or(self.details_open, Modal::uses_stick)
    }

    // --- Pictures ---

    /// The game's tile picture. Asks for it the first time and whenever the artwork changed.
    fn artwork(&mut self, model: &Model, id: i64) -> Option<(TextureId, Vec2)> {
        let path = &model.library.get(id)?.game.artwork_path;
        let entry = self.art.entry(id).or_insert(Artwork { path: None, texture: None, used: 0 });
        entry.used = self.frame;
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
            // The very first one just is there.
            self.cover_since = self.playing_cover.is_some().then(Instant::now);
            self.old_cover = self.playing_cover.replace((*version, texture)).and_then(|(_, old)| old);
        }
        self.playing_cover.as_ref()?.1.as_ref().map(TextureHandle::id)
    }

    // --- Drawing ---

    pub fn show(&mut self, ctx: &Context, model: &mut Model) -> Vec<Cmd> {
        let mut commands = Vec::new();
        self.frame += 1;
        if self.art.len() > MAX_ART {
            self.art.retain(|_, art| self.frame - art.used < FORGET_AFTER);
        }
        let layout = Layout::new(ctx.content_rect());
        if ctx.input(|i| i.pointer.delta() != Vec2::ZERO || i.pointer.any_pressed()) {
            self.nav.mouse_used();
        }
        if !model.settings.tour_done && self.modal.is_none() {
            // Once, whether it is finished or skipped.
            model.settings.tour_done = true;
            model.settings_changed();
            self.modal = Some(Modal::Tour(Box::new(Tour::new())));
        }
        let layer = self.modal.as_ref().map(Modal::layer);
        if layer != self.modal_since.0 {
            if layer.is_none() {
                // The music panel may have been looking at another player than the one that plays.
                model.media.send(MediaCommand::Prefer(None));
            }
            if layer.is_some() {
                self.closing = None;
                if self.modal_since.0.is_none() {
                    model.navigate_sound();
                }
            }
            self.modal_since = (layer, Instant::now());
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
            self.background.show(ui, layout.screen, self.screen != Screen::Home || self.details_open, model);
            let dim = ctx.animate_bool_with_time(egui::Id::new("dim"), self.screen != Screen::Home, 0.25);
            let about = ctx.animate_bool_with_time(egui::Id::new("dim for details"), self.details_open, 0.3);
            ui.painter().rect_filled(layout.screen, 0.0, theme::BACKGROUND.gamma_multiply((0.9 * dim).max(0.78 * about)));
            {
                let mut ui = child(ui, layout.screen, alpha);
                match self.screen {
                    Screen::Home => {
                        self.nav.enter(LAYER_DETAILS);
                        home::show(self, &mut ui, model, layout, &mut commands);
                    }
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
        let art = Art { cover: self.playing_cover(ctx, model), icon: self.playing_icon(ctx, model) };
        if let Some((modal, since)) = &mut self.closing {
            let t = since.elapsed().as_secs_f32() / GOING;
            if t < 1.0 {
                // Only to look at: it takes no more input, and nothing it says counts.
                self.nav.enter(LAYER_MODAL + modal.layer());
                let mut kit = Kit { nav: &mut self.nav, icons: &mut self.icons, theme: model.theme, text: 14.0 };
                let long_ago = self.modal_since.1.checked_sub(Duration::from_secs(5)).unwrap_or(self.modal_since.1);
                modal.show(ctx, &mut kit, model, self.selected_rect, art, 1.0 - t * t, long_ago, &mut Vec::new());
                ctx.request_repaint();
            } else {
                self.closing = None;
            }
        }
        if let Some(mut modal) = self.modal.take() {
            self.nav.enter(LAYER_MODAL + modal.layer());
            let mut kit = Kit { nav: &mut self.nav, icons: &mut self.icons, theme: model.theme, text: 14.0 };
            let opened = self.modal_since.1;
            let t = opened.elapsed().as_secs_f32() / COMING;
            if t < 1.0 {
                ctx.request_repaint();
            }
            let outcome = modal.show(ctx, &mut kit, model, self.selected_rect, art, ease_out_cubic(t), opened, &mut commands);
            match outcome {
                Outcome::Keep => self.modal = Some(modal),
                Outcome::Close => self.closing = Some((modal, Instant::now())),
                Outcome::MusicSettings => {
                    self.closing = Some((modal, Instant::now()));
                    self.open_music_settings(model);
                }
                Outcome::Replace(next) => {
                    self.modal = Some(next);
                    ctx.request_repaint();
                }
            }
        }
        model.hush(matches!(&self.modal, Some(Modal::Viewer(viewer)) if viewer.is_loud()));
        toasts::show(ctx, layout, model);
        self.nav.end();
        commands
    }
}

fn move_focus(ctx: &Context, nav: &mut Nav, model: &Model, dir: Dir) {
    stop_typing(ctx);
    if nav.go(dir) {
        model.navigate_sound();
    }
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
    fn pages_have_two_ends_and_settings_is_not_one() {
        assert_eq!(Screen::Home.step(-1), Screen::Home);
        assert_eq!(Screen::Home.step(1), Screen::Recent);
        assert_eq!(Screen::Library.step(1), Screen::Library);
    }
}
