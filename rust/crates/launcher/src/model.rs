//! Everything the launcher knows, independent of any window: the library, settings, scans, toasts.
//! It outlives the launcher window, so a game's playtime is recorded even if the window was closed.

use crate::app::{App, UiHandle};
use crate::input::{Action, ControllerKind};
use crate::platform::{shell, system};
use crate::services::media::{self, Media, MediaCommand, NowPlaying};
use crate::services::discord_voice::{self, DiscordVoice, Voice};
use crate::services::pool::Pool;
use crate::services::sound::{Clip, SoundPlayer};
use crate::services::spotify::{self, Music, Spotify};
use crate::services::theme::Theme;
use crate::services::updates;
use crate::services::{artwork_cache, connectivity};
use crate::ui::modals::Modal;
use cartridge_core::scanning::{self, standalone};
use cartridge_core::updates::{UpdateInfo, UpdateState};
use cartridge_core::{artwork, paths, AppSettings, Game, GameDatabase, MusicAppEntry};
use chrono::{DateTime, Utc};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MAX_RECENT: usize = 10;
const MAX_SCAN_DIRECTORIES: usize = 5;
const RESCAN_INTERVAL: Duration = Duration::from_secs(15 * 60);
const ERROR_TOAST: Duration = Duration::from_secs(6);
const STATUS_TOAST: Duration = Duration::from_secs(4);
/// Tiles right of the selected one on Home. Whatever comes after them is stacked in one more tile.
pub const CAROUSEL_SIDE: usize = 5;
/// Pictures shown in that stack.
const CAROUSEL_STACK: usize = 4;

const TILE_ASPECT: f64 = 2.0 / 3.0;
const TILE_ASPECT_TOLERANCE: f64 = 0.05;

pub struct Tile {
    pub game: Game,
    /// Since when the "Launching..." cover is up.
    pub launching: Option<Instant>,
    /// What "Revert to Previous Artwork" goes back to. The inner `None` is "no artwork".
    pub previous_artwork: Option<Option<String>>,
}

impl Tile {
    pub fn new(game: Game) -> Self {
        Self { game, launching: None, previous_artwork: None }
    }

    pub fn source_label(&self) -> Option<&'static str> {
        let path = self.game.executable_path.to_ascii_lowercase();
        if path.starts_with("steam://") {
            Some("Steam")
        } else if path.starts_with("shell:appsfolder") {
            Some("Xbox")
        } else {
            None
        }
    }

    pub fn playtime_label(&self) -> String {
        match (self.game.total_playtime_minutes / 60, self.game.total_playtime_minutes % 60) {
            // Started and closed again before a minute was up.
            (0, ..=0) if self.game.last_played_utc.is_some() => "Under 1m".into(),
            (..=0, ..=0) => "None yet".into(),
            (0, minutes) => format!("{minutes}m"),
            (hours, minutes) => format!("{hours}h {minutes}m"),
        }
    }

    pub fn last_played_label(&self) -> String {
        self.game.last_played_utc.map_or_else(|| "Never".into(), |at| ago(Utc::now(), at))
    }

    /// The wide picture for this game, if there is one on disk.
    pub fn landscape(&self) -> Option<&str> {
        [&self.game.custom_background_path, &self.game.hero_image_path]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .find(|path| Path::new(path).is_file())
    }
}

fn ago(now: DateTime<Utc>, at: DateTime<Utc>) -> String {
    let elapsed = now - at;
    match (elapsed.num_minutes(), elapsed.num_hours(), elapsed.num_days()) {
        (..1, ..) => "Just now".into(),
        (minutes, 0, _) => format!("{minutes}m ago"),
        (_, hours, 0) => format!("{hours}h ago"),
        (.., days) => format!("{days}d ago"),
    }
}

#[derive(Default)]
pub struct Library {
    pub games: Vec<Tile>,
    pub selected: Option<i64>,
    /// Ids, most recently played first.
    pub recent: Vec<i64>,
    pub search: String,
    pub show_all_on_home: bool,
}

impl Library {
    pub fn get(&self, id: i64) -> Option<&Tile> {
        self.games.iter().find(|t| t.game.id == id)
    }

    pub fn get_mut(&mut self, id: i64) -> Option<&mut Tile> {
        self.games.iter_mut().find(|t| t.game.id == id)
    }

    pub fn selected(&self) -> Option<&Tile> {
        self.get(self.selected?)
    }

    /// Ids matching the search box, in library order.
    pub fn visible(&self) -> Vec<i64> {
        let needle = self.search.to_lowercase();
        let matches = |t: &&Tile| needle.trim().is_empty() || t.game.title.to_lowercase().contains(&needle);
        self.games.iter().filter(matches).map(|t| t.game.id).collect()
    }

    /// What the Home carousel cycles through. Unticking every game shows them all rather than nothing.
    pub fn home_games(&self) -> Vec<i64> {
        let visible = self.visible();
        if self.show_all_on_home {
            return visible;
        }
        let picked: Vec<i64> = visible
            .iter()
            .copied()
            .filter(|&id| self.get(id).is_some_and(|t| t.game.include_in_home_carousel))
            .collect();
        if picked.is_empty() { visible } else { picked }
    }

    pub fn carousel(&self) -> Carousel {
        let games = self.home_games();
        if games.is_empty() {
            return Carousel::default();
        }
        let centre = position(&games, self.selected);
        let side = CAROUSEL_SIDE.min(games.len() - 1); // never the same game twice
        let game = |offset: usize| games[(centre + offset) % games.len()];
        Carousel {
            slots: (0..=side).map(game).collect(),
            stack: (side + 1..games.len()).take(CAROUSEL_STACK).map(game).collect(),
            stacked: games.len() - side - 1,
        }
    }

    /// Moves along the carousel, wrapping at both ends. True if the selection changed.
    pub fn step_home(&mut self, step: isize) -> bool {
        let games = self.home_games();
        if games.is_empty() {
            return false;
        }
        let next = (position(&games, self.selected) as isize + step).rem_euclid(games.len() as isize) as usize;
        self.select(games[next])
    }

    pub fn select(&mut self, id: i64) -> bool {
        self.selected.replace(id) != Some(id)
    }

    pub fn rebuild_recent(&mut self) {
        let mut played: Vec<_> =
            self.games.iter().filter_map(|t| Some((t.game.last_played_utc?, t.game.id))).collect();
        played.sort_by_key(|&(at, _)| std::cmp::Reverse(at));
        self.recent = played.into_iter().take(MAX_RECENT).map(|(_, id)| id).collect();
    }

    fn knows_path(&self, path: &str) -> bool {
        self.games.iter().any(|t| t.game.executable_path.eq_ignore_ascii_case(path))
    }
}

/// Where `selected` sits in `ids`. A selection that is filtered out counts as the first entry.
pub fn position(ids: &[i64], selected: Option<i64>) -> usize {
    selected.and_then(|id| ids.iter().position(|&other| other == id)).unwrap_or(0)
}

#[derive(Default, Debug, PartialEq)]
pub struct Carousel {
    /// Ids from the selected game rightwards.
    pub slots: Vec<i64>,
    /// The first few games that didn't fit in the row.
    pub stack: Vec<i64>,
    /// How many didn't fit altogether.
    pub stacked: usize,
}

#[derive(Default)]
pub struct Storage {
    pub percent: f32,
    pub used_gb: f64,
    pub free_gb: f64,
}

pub struct Model {
    pub ui: UiHandle,
    db: GameDatabase,
    pub settings: AppSettings,
    pub theme: Theme,
    pub library: Library,
    pub sound: SoundPlayer,
    pub media: Media,
    pub now_playing: Option<NowPlaying>,
    pub now_playing_icon: Option<egui::ColorImage>,
    /// The track's cover, and a number that changes with it.
    pub now_playing_cover: (u64, Option<egui::ColorImage>),
    pub discord: DiscordVoice,
    pub voice: Voice,
    pub has_discord: bool,
    pub spotify: Spotify,
    pub music: Music,
    /// How to start Spotify, if it is on this PC.
    spotify_app: Option<String>,

    pub controller: ControllerKind,
    pub controller_battery: Option<u8>,
    pub device_battery: Option<system::Battery>,
    pub cursor_locked: bool,
    pub connection: connectivity::Connection,
    pub running_title: Option<String>,

    pub error: Option<(String, Instant)>,
    pub status: Option<(String, Instant)>,
    /// A release the user has to install themselves.
    pub update: Option<UpdateInfo>,
    /// One the background service takes care of.
    pub update_state: UpdateState,
    /// It just became ready, so ask about restarting.
    pub update_prompt: bool,
    pub downloading_update: bool,

    pub scanning: bool,
    pub finding: bool,
    pub scan_directory: Option<String>,
    pub recursive_scan: bool,
    pub drives: Vec<String>,
    pub storage: Storage,
    /// A file dialog is up. Our own windows ignore the gamepad meanwhile.
    pub dialog_open: bool,
    pub dialog_parent: Option<isize>,

    /// Slow, network-bound work.
    downloads: Pool,
    /// Image decoding.
    pub decoding: Pool,
    heroes_tried: HashSet<i64>,
    next_rescan: Instant,
    pub started: Instant,
}

impl Model {
    pub fn new(ui: UiHandle) -> Result<Self, Box<dyn std::error::Error>> {
        let db = GameDatabase::open(paths::database())?;
        let mut settings = AppSettings::load();
        if settings.scan_directories.is_empty() {
            settings.scan_directories =
                standalone::program_files_dirs().iter().map(|d| d.to_string_lossy().into_owned()).collect();
            let _ = settings.save();
        }
        let media = Media::start({
            let ui = ui.clone();
            move |event| {
                ui.post(move |app| {
                    let model = &mut app.model;
                    match event {
                        media::Event::Playing(state, icon) => {
                            let same_app = state.as_ref().map(|s| &s.app) == model.now_playing.as_ref().map(|s| &s.app);
                            if !same_app {
                                model.now_playing_icon = icon;
                            }
                            model.now_playing = state;
                        }
                        media::Event::Cover(cover) => model.now_playing_cover = (model.now_playing_cover.0 + 1, cover),
                    }
                })
            }
        });
        let library = Library {
            games: db.all_games()?.into_iter().map(Tile::new).collect(),
            show_all_on_home: settings.home_show_all_games,
            ..Default::default()
        };
        let mut model = Self {
            db,
            theme: Theme::new(&settings.theme_accent_color1, &settings.theme_accent_color2),
            library,
            sound: SoundPlayer::start(),
            media,
            now_playing: None,
            now_playing_icon: None,
            now_playing_cover: (0, None),
            discord: DiscordVoice::start(ui.clone()),
            voice: Voice::default(),
            has_discord: discord_voice::installed().is_some(),
            spotify: Spotify::start(ui.clone()),
            music: Music::default(),
            spotify_app: spotify::installed(),
            controller: ControllerKind::Keyboard,
            controller_battery: None,
            device_battery: system::battery(),
            cursor_locked: false,
            connection: connectivity::Connection::Other,
            running_title: None,
            error: None,
            status: None,
            update: None,
            update_state: UpdateState::default(),
            update_prompt: false,
            downloading_update: false,
            scanning: false,
            finding: false,
            scan_directory: settings.scan_directories.first().cloned(),
            recursive_scan: false,
            drives: standalone::fixed_drives(),
            storage: Storage::default(),
            dialog_open: false,
            dialog_parent: None,
            downloads: Pool::new("downloads", 3),
            decoding: Pool::new("decode", 3),
            heroes_tried: HashSet::new(),
            next_rescan: Instant::now() + RESCAN_INTERVAL,
            started: Instant::now(),
            settings,
            ui,
        };
        model.library.selected = model.library.games.first().map(|t| t.game.id);
        model.library.rebuild_recent();
        model.refresh_storage();
        for id in model.library.games.iter().map(|t| t.game.id).collect::<Vec<_>>() {
            model.fetch_missing_artwork(id);
        }
        if model.library.games.is_empty() {
            model.rescan_quietly();
        }
        model.start_connectivity_probe();
        Ok(model)
    }

    /// Once a second or so, while the launcher window is open.
    pub fn tick(&mut self, now: Instant) {
        self.device_battery = system::battery();
        if now >= self.next_rescan {
            self.next_rescan = now + RESCAN_INTERVAL;
            self.rescan_quietly();
            self.refresh_storage();
        }
    }

    pub fn expire_toasts(&mut self, now: Instant) {
        self.error.take_if(|(_, until)| now >= *until);
        self.status.take_if(|(_, until)| now >= *until);
    }

    pub fn show_error(&mut self, message: impl Into<String>) {
        self.error = Some((message.into(), Instant::now() + ERROR_TOAST));
    }

    pub fn show_status(&mut self, message: impl Into<String>) {
        self.status = Some((message.into(), Instant::now() + STATUS_TOAST));
    }

    // --- Small conveniences for the views ---

    pub fn navigate_sound(&self) {
        if self.settings.navigation_sound_enabled {
            self.sound.play(Clip::Navigate);
        }
    }

    pub fn confirm_sound(&self) {
        if self.settings.confirm_sound_enabled {
            self.sound.play(Clip::Confirm);
        }
    }

    pub fn tab_sound(&self) {
        if self.settings.tab_switch_sound_enabled {
            self.sound.play(Clip::TabSwitch);
        }
    }

    pub fn label(&self, action: Action) -> &'static str {
        crate::input::label(self.controller, action)
    }

    pub fn controller_connected(&self) -> bool {
        self.controller != ControllerKind::Keyboard
    }

    /// (is it the controller's, battery) for the header, the controller's battery first.
    pub fn battery(&self) -> Option<(bool, system::Battery)> {
        self.controller_battery
            .map(|p| (true, system::Battery { percent: p, plugged_in: false }))
            .or(self.device_battery.map(|b| (false, b)))
    }

    pub fn uptime_label(&self) -> String {
        let minutes = self.started.elapsed().as_secs() / 60;
        if minutes >= 60 { format!("{}h {}m", minutes / 60, minutes % 60) } else { format!("{minutes}m") }
    }

    pub fn storage_drive(&self) -> String {
        let saved = self.settings.storage_drive_letter.clone().filter(|d| self.drives.contains(d));
        saved.unwrap_or_else(paths::system_drive)
    }

    pub fn refresh_storage(&mut self) {
        // A drive that vanished keeps its last numbers.
        if let Some((total, free)) = system::disk_space(&self.storage_drive()) {
            const GB: f64 = 1_073_741_824.0;
            let used = total.saturating_sub(free);
            self.storage = Storage {
                percent: if total > 0 { (100.0 * used as f64 / total as f64) as f32 } else { 0.0 },
                used_gb: used as f64 / GB,
                free_gb: free as f64 / GB,
            };
        }
    }

    // --- Settings ---

    /// Call after changing `settings`: applies what needs applying and writes the file.
    pub fn settings_changed(&mut self) {
        self.theme = Theme::new(&self.settings.theme_accent_color1, &self.settings.theme_accent_color2);
        self.library.show_all_on_home = self.settings.home_show_all_games;
        if let Err(error) = self.settings.save() {
            self.show_error(format!("Couldn't save settings: {error}"));
        }
    }

    pub fn add_scan_directory(&mut self, directory: &str) {
        remember_directory(&mut self.settings.scan_directories, directory);
        self.scan_directory = Some(directory.to_owned());
        self.settings_changed();
    }

    // --- File dialogs ---

    /// Runs a file dialog on its own thread, so the UI keeps drawing behind it, and hands the pick to
    /// `then` back on the UI thread. Cancelling passes `None`.
    fn dialog(
        &mut self,
        show: impl FnOnce(rfd::FileDialog) -> Option<PathBuf> + Send + 'static,
        then: impl FnOnce(&mut App, Option<PathBuf>) + Send + 'static,
    ) {
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        let (ui, parent) = (self.ui.clone(), self.dialog_parent);
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new();
            if let Some(parent) = parent.and_then(ParentWindow::new) {
                dialog = dialog.set_parent(&parent);
            }
            let picked = show(dialog);
            ui.post(move |app| {
                app.model.dialog_open = false;
                then(app, picked);
            });
        });
    }

    fn pick_file(
        &mut self,
        title: String,
        filter: (&'static str, &'static [&'static str]),
        then: impl FnOnce(&mut App, Option<PathBuf>) + Send + 'static,
    ) {
        self.dialog(move |d| d.set_title(title).add_filter(filter.0, filter.1).pick_file(), then);
    }

    pub fn pick_folder(&mut self, title: &'static str, then: impl FnOnce(&mut App, PathBuf) + Send + 'static) {
        self.dialog(
            move |d| d.set_title(title).pick_folder(),
            |app, picked| {
                if let Some(folder) = picked {
                    then(app, folder);
                }
            },
        );
    }

    // --- Library changes ---

    pub fn add_game_with_dialog(&mut self) {
        self.pick_file("Select game executable".into(), EXECUTABLES, |app, exe| {
            let Some(exe) = exe else { return };
            app.model.pick_file("Select artwork (optional, cancel to skip)".into(), IMAGES, move |app, art| {
                let model = &mut app.model;
                let mut game = Game::new(file_stem(&exe), exe.to_string_lossy());
                game.artwork_path = art
                    .and_then(|art| artwork_cache::copy_into_storage(&art).ok())
                    .map(|path| path.to_string_lossy().into_owned());
                if let Some(id) = model.insert(game) {
                    model.library.select(id);
                }
            });
        });
    }

    fn insert(&mut self, mut game: Game) -> Option<i64> {
        match self.db.add_game(&game) {
            Ok(id) => {
                game.id = id;
                self.library.games.push(Tile::new(game));
                self.fetch_missing_artwork(id);
                Some(id)
            }
            Err(error) => {
                self.show_error(format!("Couldn't add \"{}\": {error}", game.title));
                None
            }
        }
    }

    pub fn remove_game(&mut self, id: i64) {
        let Some(index) = self.library.games.iter().position(|t| t.game.id == id) else { return };
        if let Err(error) = self.db.delete_game(id) {
            let title = &self.library.games[index].game.title;
            return self.show_error(format!("Couldn't remove \"{title}\": {error}"));
        }
        let game = self.library.games.remove(index).game;
        if self.library.selected == Some(id) {
            self.library.selected = self.library.games.first().map(|t| t.game.id);
        }
        self.library.rebuild_recent();
        artwork::purge_downloads(&game.title, id);
        for path in [&game.artwork_path, &game.hero_image_path, &game.custom_background_path] {
            artwork_cache::purge(path.as_deref());
        }
    }

    pub fn rename_game(&mut self, id: i64, title: &str) {
        let title = title.trim();
        let Some(tile) = self.library.games.iter_mut().find(|t| t.game.id == id) else { return };
        if title.is_empty() || title == tile.game.title {
            return;
        }
        match self.db.update_title(id, title) {
            Ok(()) => tile.game.title = title.to_owned(),
            Err(error) => self.show_error(format!("Couldn't rename the game: {error}")),
        }
    }

    pub fn change_artwork_with_dialog(&mut self, id: i64) {
        let Some(tile) = self.library.get(id) else { return };
        self.pick_file(format!("Choose artwork for {}", tile.game.title), IMAGES, move |app, picked| {
            let Some(path) = picked else { return };
            let Some(image) = artwork_cache::decode(&path) else {
                return app.model.show_error("Couldn't read that image.");
            };
            let aspect = image.width() as f64 / image.height() as f64;
            if (aspect - TILE_ASPECT).abs() > TILE_ASPECT_TOLERANCE {
                return app.open_modal(Modal::crop(id, image));
            }
            match artwork_cache::copy_into_storage(&path) {
                Ok(copy) => app.model.set_artwork(id, &copy.to_string_lossy()),
                Err(error) => app.model.show_error(format!("Couldn't set that artwork: {error}")),
            }
        });
    }

    pub fn set_artwork(&mut self, id: i64, path: &str) {
        let Some(tile) = self.library.games.iter_mut().find(|t| t.game.id == id) else { return };
        match self.db.update_artwork_path(id, Some(path)) {
            Ok(()) => {
                tile.previous_artwork = Some(tile.game.artwork_path.replace(path.to_owned()));
            }
            Err(error) => self.show_error(format!("Couldn't set that artwork: {error}")),
        }
    }

    pub fn revert_artwork(&mut self, id: i64) {
        let Some(tile) = self.library.games.iter_mut().find(|t| t.game.id == id) else { return };
        let Some(previous) = tile.previous_artwork.take() else { return };
        let result = self.db.update_artwork_path(id, previous.as_deref());
        tile.game.artwork_path = previous;
        if let Err(error) = result {
            self.show_error(format!("Couldn't revert the artwork: {error}"));
        }
    }

    pub fn change_background_with_dialog(&mut self, id: i64) {
        let Some(tile) = self.library.get(id) else { return };
        self.pick_file(format!("Choose a Home background for {}", tile.game.title), BACKGROUNDS, move |app, picked| {
            let Some(path) = picked else { return };
            let stored = artwork_cache::copy_into_storage(&path).map(|p| p.to_string_lossy().into_owned());
            match stored {
                Ok(path) => app.model.set_custom_background(id, Some(path)),
                Err(error) => app.model.show_error(format!("Couldn't set that background: {error}")),
            }
        });
    }

    pub fn set_custom_background(&mut self, id: i64, path: Option<String>) {
        let Some(tile) = self.library.games.iter_mut().find(|t| t.game.id == id) else { return };
        match self.db.update_custom_background_path(id, path.as_deref()) {
            Ok(()) => tile.game.custom_background_path = path,
            Err(error) => self.show_error(format!("Couldn't change the background: {error}")),
        }
    }

    pub fn set_on_home(&mut self, id: i64, include: bool) {
        let Some(tile) = self.library.games.iter_mut().find(|t| t.game.id == id) else { return };
        match self.db.update_include_in_home_carousel(id, include) {
            Ok(()) => tile.game.include_in_home_carousel = include,
            Err(error) => self.show_error(format!("Couldn't save that: {error}")),
        }
    }

    pub fn record_played(&mut self, id: i64) {
        let now = Utc::now();
        if let Some(tile) = self.library.get_mut(id) {
            tile.game.last_played_utc = Some(now);
        }
        let result = self.db.update_last_played(id, now);
        self.library.rebuild_recent();
        self.library.select(id);
        if let Err(error) = result {
            self.show_error(format!("Couldn't update the play history: {error}"));
        }
    }

    pub fn record_playtime(&mut self, id: i64, minutes: i64) {
        if let Some(tile) = self.library.get_mut(id) {
            tile.game.total_playtime_minutes += minutes;
        }
        if let Err(error) = self.db.add_playtime(id, minutes) {
            self.show_error(format!("Couldn't save the playtime: {error}"));
        }
    }

    // --- Downloaded artwork ---

    fn fetch_missing_artwork(&self, id: i64) {
        let Some(tile) = self.library.get(id).filter(|t| {
            t.game.artwork_path.is_none() || artwork::may_have_sharper_box_art(&t.game)
        }) else { return };
        let (game, ui) = (tile.game.clone(), self.ui.clone());
        let before = game.artwork_path.clone();
        self.downloads.run(move || {
            let Some(path) = artwork::fetch_box_art(&game) else { return };
            let path = path.to_string_lossy().into_owned();
            ui.post(move |app| {
                let model = &mut app.model;
                // The user may have picked something, or removed the game, in the meantime.
                let Some(tile) = model.library.get_mut(id).filter(|t| t.game.artwork_path == before) else { return };
                if tile.game.artwork_path.as_deref() == Some(path.as_str()) {
                    return;
                }
                tile.game.artwork_path = Some(path.clone());
                let _ = model.db.update_artwork_path(id, Some(&path));
            });
        });
    }

    /// Looks for a wide still banner, once per game and session.
    pub fn fetch_missing_hero(&mut self, id: i64) {
        let Some(tile) = self.library.get(id).filter(|t| {
            t.game.hero_image_path.as_deref().is_none_or(artwork::is_animated_download)
        }) else { return };
        if !self.heroes_tried.insert(id) {
            return;
        }
        let (game, ui) = (tile.game.clone(), self.ui.clone());
        self.downloads.run(move || {
            let Some(path) = artwork::fetch_hero(&game) else { return };
            let path = path.to_string_lossy().into_owned();
            ui.post(move |app| {
                let model = &mut app.model;
                let Some(tile) = model.library.get_mut(id) else { return };
                let old = tile.game.hero_image_path.clone();
                if old.as_deref() == Some(path.as_str()) {
                    return;
                }
                tile.game.hero_image_path = Some(path.clone());
                let _ = model.db.update_hero_image_path(id, Some(&path));
                artwork_cache::purge(old.as_deref());
            });
        });
    }

    // --- Scanning ---

    fn import(&mut self, found: Vec<Game>) -> usize {
        let mut added = 0;
        for game in found {
            // Also catches duplicates within one scan, since each import joins the library at once.
            if !self.library.knows_path(&game.executable_path) && self.insert(game).is_some() {
                added += 1;
            }
        }
        if self.library.selected.is_none() {
            self.library.selected = self.library.games.first().map(|t| t.game.id);
        }
        added
    }

    fn rescan_quietly(&mut self) {
        let ui = self.ui.clone();
        std::thread::spawn(move || {
            let (found, failed) = scanning::scan_trusted_sources();
            log_failures(&failed);
            ui.post(move |app| {
                app.model.import(found);
            });
        });
    }

    pub fn scan_for_games(&mut self) {
        if std::mem::replace(&mut self.scanning, true) {
            return;
        }
        let ui = self.ui.clone();
        std::thread::spawn(move || {
            let (found, failed) = scanning::scan_trusted_sources();
            log_failures(&failed);
            let failed = failed.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", ");
            ui.post(move |app| {
                let model = &mut app.model;
                model.scanning = false;
                let total = found.len();
                let added = model.import(found);
                log_scan(&format!("Scan for Games: found {total}, imported {added} new, failed [{failed}]"));
                if !failed.is_empty() {
                    model.show_error(format!("Couldn't scan {failed}. See scan.log for details."));
                } else if added > 0 {
                    model.show_status(format!("Added {added} new game(s)."));
                } else {
                    model.show_status("No new games found.");
                }
            });
        });
    }

    /// "Find More Games": the results open in a dialog to pick from.
    pub fn find_more_games(&mut self) {
        if std::mem::replace(&mut self.finding, true) {
            return;
        }
        let (directory, recursive) = (self.scan_directory.clone(), self.recursive_scan);
        self.scan_candidates(directory.clone(), recursive, move |app, found| {
            app.model.finding = false;
            app.open_modal(Modal::scan_results(directory, recursive, found));
        });
    }

    pub fn scan_candidates(
        &self,
        directory: Option<String>,
        recursive: bool,
        then: impl FnOnce(&mut App, Vec<Game>) + Send + 'static,
    ) {
        let ui = self.ui.clone();
        std::thread::spawn(move || {
            let found = scanning::scan_candidates(directory.as_deref(), recursive);
            ui.post(move |app| {
                let library = &app.model.library;
                let new: Vec<Game> = found.into_iter().filter(|g| !library.knows_path(&g.executable_path)).collect();
                let place = directory.as_deref().unwrap_or("(default sweep)");
                log_scan(&format!(
                    "Find More Games: directory=[{place}] recursive={recursive} -> {} candidate(s)",
                    new.len()
                ));
                then(app, new);
            });
        });
    }

    pub fn import_picked(&mut self, games: Vec<Game>) {
        let added = self.import(games);
        if added > 0 {
            self.show_status(format!("Added {added} new game(s)."));
        }
    }

    // --- Music apps ---

    pub fn add_music_app_with_dialog(&mut self) {
        self.pick_file("Select music app executable".into(), EXECUTABLES, |app, picked| {
            let Some(exe) = picked else { return };
            let entry = MusicAppEntry { name: file_stem(&exe), executable_path: exe.to_string_lossy().into_owned() };
            app.model.settings.music_apps.push(entry);
            app.model.settings_changed();
        });
    }

    /// Spotify first when it is on this PC, then the ones the user added.
    pub fn music_apps(&self) -> Vec<MusicAppEntry> {
        let added = &self.settings.music_apps;
        let found = self.spotify_app.iter().filter(|_| !added.iter().any(|a| media::is_spotify(&a.executable_path)));
        found.map(|target| MusicAppEntry { name: "Spotify".into(), executable_path: target.clone() }).chain(added.iter().cloned()).collect()
    }

    pub fn start_spotify(&mut self) {
        if let Some(index) = self.music_apps().iter().position(|a| media::is_spotify(&a.executable_path)) {
            self.launch_music_app(index);
        }
    }

    pub fn launch_music_app(&mut self, index: usize) {
        let Some(app) = self.music_apps().get(index).cloned() else { return };
        match shell::open(&app.executable_path, None, true) {
            Ok(_) => self.media.send(MediaCommand::Resume(app.executable_path)),
            Err(error) => self.show_error(format!("Couldn't launch \"{}\": {}", app.name, error.message())),
        }
    }

    // --- Web and updates ---

    pub fn open_url(&mut self, url: &str) {
        if shell::open(url, None, false).is_err() {
            self.show_error("Couldn't open the browser.");
        }
    }

    pub fn search_images(&mut self, query: &str) {
        self.open_url(&format!("https://www.google.com/search?tbm=isch&q={}", artwork::percent_encode(query)));
    }

    pub fn install_update(&mut self) {
        let Some(update) = self.update.clone() else { return };
        if update.download_url.as_deref().unwrap_or_default().is_empty() {
            self.update = None;
            return self.open_release_page(&update);
        }
        if std::mem::replace(&mut self.downloading_update, true) {
            return;
        }
        let ui = self.ui.clone();
        std::thread::spawn(move || {
            let result = updates::download_and_run(&update);
            ui.post(move |app| {
                app.model.downloading_update = false;
                app.model.update = None;
                if result.is_err() {
                    app.model.show_error(
                        "Couldn't download the update automatically, so the release page is opening instead.",
                    );
                    app.model.open_release_page(&update);
                }
            });
        });
    }

    /// The address comes from the network, so only a real web page is ever passed to the shell.
    fn open_release_page(&mut self, update: &UpdateInfo) {
        if update.release_url.starts_with("https://") {
            self.open_url(&update.release_url);
        }
    }

    fn start_connectivity_probe(&self) {
        let ui = self.ui.clone();
        let _ = std::thread::Builder::new().name("connectivity".into()).spawn(move || {
            let mut known = connectivity::Connection::Other;
            loop {
                let connection = connectivity::current();
                if connection != known {
                    known = connection;
                    ui.post(move |app| app.model.connection = connection);
                }
                std::thread::sleep(connectivity::PROBE_INTERVAL);
            }
        });
    }
}

const EXECUTABLES: (&str, &[&str]) = ("Executable", &["exe"]);
const IMAGES: (&str, &[&str]) = ("Images", &["png", "jpg", "jpeg"]);
const BACKGROUNDS: (&str, &[&str]) = ("Images", &["png", "jpg", "jpeg", "gif", "webp"]);

fn file_stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Moves `directory` to the front of the most-recently-used list.
fn remember_directory(list: &mut Vec<String>, directory: &str) {
    list.retain(|d| !d.eq_ignore_ascii_case(directory));
    list.insert(0, directory.to_owned());
    list.truncate(MAX_SCAN_DIRECTORIES);
}

fn log_scan(message: &str) {
    paths::append_log("scan.log", message);
}

fn log_failures(failed: &[(&'static str, std::io::Error)]) {
    for (name, error) in failed {
        log_scan(&format!("{name} scanner failed: {error}"));
    }
}

/// Lets a dialog on another thread belong to the launcher window.
struct ParentWindow(raw_window_handle::Win32WindowHandle);

impl ParentWindow {
    fn new(hwnd: isize) -> Option<Self> {
        std::num::NonZeroIsize::new(hwnd).map(|h| Self(raw_window_handle::Win32WindowHandle::new(h)))
    }
}

impl raw_window_handle::HasWindowHandle for ParentWindow {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        // SAFETY: Windows checks the handle itself; a stale one just means an unowned dialog.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(self.0.into()) })
    }
}

impl raw_window_handle::HasDisplayHandle for ParentWindow {
    fn display_handle(&self) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::windows())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(count: i64) -> Library {
        let games = (1..=count)
            .map(|id| Tile::new(Game { id, ..Game::new(format!("Game {id}"), format!("C:\\{id}.exe")) }))
            .collect();
        Library { games, selected: Some(1), show_all_on_home: true, ..Default::default() }
    }

    #[test]
    fn carousel_wraps_and_never_repeats() {
        let mut l = library(3);
        l.selected = Some(3);
        assert_eq!(l.carousel(), Carousel { slots: vec![3, 1, 2], ..Default::default() });
        let big = library(20).carousel();
        assert_eq!((big.slots, big.stack, big.stacked), ((1..=6).collect(), vec![7, 8, 9, 10], 14));
        let seven = library(7).carousel();
        assert_eq!((seven.slots.len(), seven.stack, seven.stacked), (6, vec![7], 1));
        assert_eq!(library(0).carousel(), Carousel::default());

        assert!(l.step_home(1));
        assert_eq!(l.selected, Some(1));
        l.step_home(-1);
        assert_eq!(l.selected, Some(3));
        assert!(!library(1).step_home(1));
        assert!(!library(0).step_home(1));
    }

    #[test]
    fn home_shows_picked_games_or_everything() {
        let mut l = library(3);
        l.show_all_on_home = false;
        l.games[0].game.include_in_home_carousel = false;
        assert_eq!(l.home_games(), [2, 3]);
        l.games.iter_mut().for_each(|t| t.game.include_in_home_carousel = false);
        assert_eq!(l.home_games(), [1, 2, 3]);
    }

    #[test]
    fn search_and_recent() {
        let mut l = library(12);
        l.search = "GAME 1".into();
        assert_eq!(l.visible(), [1, 10, 11, 12]);
        l.search = "  ".into();
        assert_eq!(l.visible().len(), 12);
        for t in &mut l.games {
            t.game.last_played_utc = DateTime::from_timestamp(t.game.id * 100, 0);
        }
        l.games[4].game.last_played_utc = None;
        l.rebuild_recent();
        assert_eq!(l.recent, [12, 11, 10, 9, 8, 7, 6, 4, 3, 2]);
    }

    #[test]
    fn labels() {
        let at = |minutes: i64| ago(DateTime::from_timestamp(1_000_000, 0).unwrap(), DateTime::from_timestamp(1_000_000 - minutes * 60, 0).unwrap());
        assert_eq!([at(-5), at(0), at(59), at(60), at(1439), at(2880)], ["Just now", "Just now", "59m ago", "1h ago", "23h ago", "2d ago"]);
        let mut tile = Tile::new(Game::new("x", "steam://rungameid/1"));
        assert_eq!(tile.source_label(), Some("Steam"));
        assert_eq!(tile.playtime_label(), "None yet");
        tile.game.last_played_utc = DateTime::from_timestamp(0, 0);
        assert_eq!(tile.playtime_label(), "Under 1m");
        tile.game.total_playtime_minutes = 125;
        assert_eq!(tile.playtime_label(), "2h 5m");
    }

    #[test]
    fn scan_directories_are_most_recent_first() {
        let mut list: Vec<String> = ["a", "b", "c", "d", "e"].map(String::from).to_vec();
        remember_directory(&mut list, "C");
        assert_eq!(list, ["C", "a", "b", "d", "e"]);
        remember_directory(&mut list, "f");
        assert_eq!(list, ["f", "C", "a", "b", "d"]);
    }
}
