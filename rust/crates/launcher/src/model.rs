//! Everything the launcher knows, independent of any window: the library, settings, scans, toasts.
//! It outlives the launcher window, so a game's playtime is recorded even if the window was closed.

use crate::app::{App, UiHandle};
use crate::input::{Action, ControllerKind};
use crate::platform::{shell, system};
use crate::services::media::{self, service_of, Media, MediaCommand, NowPlaying, Service};
use crate::services::discord_voice::{self, DiscordVoice, Voice};
use crate::services::pool::Pool;
use crate::services::sound::{Clip, SoundPlayer};
use crate::services::spotify::{self, Music, Spotify};
use crate::services::theme::Theme;
use crate::services::updates;
use crate::services::{artwork_cache, cleanup, connectivity, youtube};
use crate::ui::modals::Modal;
use cartridge_core::scanning::{self, standalone};
use cartridge_core::updates::{UpdateInfo, UpdateState};
use cartridge_core::{artwork, game_info, paths, AppSettings, Game, GameDatabase, MusicAppEntry, SavedPlaylist};
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a music app gets to start playing after it was opened from here.
const MUSIC_TIMEOUT: Duration = Duration::from_secs(20);
/// A playlist that was just opened doesn't count as playing before this, since the one before may still be.
const MUSIC_SETTLE: Duration = Duration::from_secs(2);
const MAX_RECENT: usize = 10;
const MAX_SCAN_DIRECTORIES: usize = 5;
const RESCAN_INTERVAL: Duration = Duration::from_secs(15 * 60);
const ERROR_TOAST: Duration = Duration::from_secs(6);
const STATUS_TOAST: Duration = Duration::from_secs(4);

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
    /// Home stands on the tile after the last game, which leads to the whole library.
    pub at_end: bool,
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

    /// One step along the row, which has two ends. The last stop is the tile after the games. True if anything
    /// changed.
    pub fn step_home(&mut self, step: isize) -> bool {
        let games = self.home_games();
        if games.is_empty() {
            return false;
        }
        if self.at_end {
            self.at_end = step >= 0;
            return !self.at_end;
        }
        let at = position(&games, self.selected);
        match at.checked_add_signed(step) {
            Some(next) if next < games.len() => self.select(games[next]),
            Some(_) => {
                self.at_end = true;
                true
            }
            None => false,
        }
    }

    /// To the first or the last game.
    pub fn jump_home(&mut self, last: bool) -> bool {
        let games = self.home_games();
        let end = if last { games.last() } else { games.first() };
        let moved = std::mem::take(&mut self.at_end);
        end.is_some_and(|&id| self.select(id)) || moved
    }

    /// What is shown next when nobody touches anything. Starts over after the last one.
    pub fn cycle_home(&mut self) {
        let games = self.home_games();
        if !games.is_empty() {
            self.select(games[(position(&games, self.selected) + 1) % games.len()]);
        }
    }

    pub fn select(&mut self, id: i64) -> bool {
        self.at_end = false;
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

/// What YouTube says is in a playlist.
pub enum Songs {
    Found(Vec<youtube::Song>),
    /// Private, empty, or not reachable.
    Hidden,
}

/// A music app that was opened from here and hasn't shown up as playing yet.
#[derive(Debug, Clone)]
pub struct Opening {
    pub name: String,
    pub service: Service,
    since: Instant,
    /// Its window came to the front, so the launcher has to come back once it plays.
    come_back: bool,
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
    pub opening: Option<Opening>,
    /// When a skip button was last used, and whether it was the forward one.
    pub skipped: Option<(Instant, bool)>,
    /// What the play button was just pressed for. Until the player has caught up, its reports may be stale.
    wanted: Option<(bool, Instant)>,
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
    /// The same for YouTube Music.
    youtube_app: Option<String>,
    pub adding_playlist: bool,
    /// Songs by playlist. `None` inside while they are being asked for.
    pub songs: HashMap<String, Option<Songs>>,
    /// The music was paused for a trailer.
    hushed: bool,

    pub controller: ControllerKind,
    pub controller_battery: Option<u8>,
    pub device_battery: Option<system::Battery>,
    pub cursor_locked: bool,
    pub connection: connectivity::Connection,
    pub running_title: Option<String>,
    pub running_id: Option<i64>,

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
    /// What clearing the cache would free, once known.
    pub cache_size: Option<u64>,
    pub clearing: bool,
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
            settings.scan_directories = default_scan_directories();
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
                            if let (Some(playing), Some((wanted, at))) = (&mut model.now_playing, model.wanted) {
                                if same_app && at.elapsed() < media::CATCH_UP {
                                    playing.playing = wanted;
                                }
                            }
                            if model.music_arrived() {
                                app.show_launcher();
                            }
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
            opening: None,
            skipped: None,
            wanted: None,
            now_playing_icon: None,
            now_playing_cover: (0, None),
            discord: DiscordVoice::start(ui.clone()),
            voice: Voice::default(),
            has_discord: discord_voice::installed().is_some(),
            spotify: Spotify::start(ui.clone()),
            music: Music::default(),
            spotify_app: spotify::installed(),
            youtube_app: youtube::installed(),
            adding_playlist: false,
            songs: HashMap::new(),
            hushed: false,
            controller: ControllerKind::Keyboard,
            controller_battery: None,
            device_battery: system::battery(),
            cursor_locked: false,
            connection: connectivity::Connection::Other,
            running_title: None,
            running_id: None,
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
            cache_size: None,
            clearing: false,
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
        model.restore_pictures();
        if model.library.games.is_empty() {
            model.rescan_quietly();
        }
        model.follow_connection();
        let pictures = model.pictures_in_use();
        model.decoding.run(move || artwork_cache::tidy(&pictures));
        Ok(model)
    }

    /// Once a second or so, while the launcher window is open.
    pub fn tick(&mut self, now: Instant) {
        self.device_battery = system::battery();
        self.follow_opening();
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

    // --- Making room ---

    fn pictures_in_use(&self) -> Vec<String> {
        let games = self.library.games.iter();
        let paths = games.flat_map(|t| [&t.game.artwork_path, &t.game.hero_image_path, &t.game.custom_background_path, t.previous_artwork.as_ref().unwrap_or(&None)]);
        paths.flatten().cloned().collect()
    }

    /// Downloads what is missing, also for games whose pictures were deleted from our folder.
    fn restore_pictures(&mut self) {
        let gone = |path: &Option<String>| {
            path.as_deref().map(Path::new).is_some_and(|p| p.starts_with(paths::data_dir()) && !p.exists())
        };
        for tile in &mut self.library.games {
            let game = &mut tile.game;
            if gone(&game.artwork_path) {
                game.artwork_path = None;
                let _ = self.db.update_artwork_path(game.id, None);
            }
            if gone(&game.hero_image_path) {
                game.hero_image_path = None;
                let _ = self.db.update_hero_image_path(game.id, None);
            }
            if gone(&game.custom_background_path) {
                game.custom_background_path = None;
                let _ = self.db.update_custom_background_path(game.id, None);
            }
            if tile.previous_artwork.as_ref().is_some_and(gone) {
                tile.previous_artwork = None;
            }
        }
        self.heroes_tried.clear();
        for id in self.library.games.iter().map(|t| t.game.id).collect::<Vec<_>>() {
            self.fetch_missing_artwork(id);
        }
    }

    pub fn measure_cache(&self) {
        let (pictures, ui) = (self.pictures_in_use(), self.ui.clone());
        self.background(move || {
            let size = cleanup::size(&pictures);
            ui.post(move |app| app.model.cache_size = Some(size));
        });
    }

    pub fn clear_cache(&mut self) {
        if std::mem::replace(&mut self.clearing, true) {
            return;
        }
        let (pictures, ui) = (self.pictures_in_use(), self.ui.clone());
        self.background(move || {
            let freed = cleanup::clear(&pictures);
            ui.post(move |app| {
                let model = &mut app.model;
                model.clearing = false;
                model.cache_size = Some(0);
                model.songs.clear();
                model.restore_pictures();
                model.show_status(format!("Freed {}.", cleanup::label(freed)));
            });
        });
    }

    /// As it was when new, apart from the games, their playtime and the pictures picked for them.
    pub fn reset(&mut self) {
        self.spotify.sign_out();
        self.discord.sign_out();
        // How the window is open right now doesn't change until the next start.
        let fullscreen_enabled = self.settings.fullscreen_enabled;
        self.settings = AppSettings { fullscreen_enabled, scan_directories: default_scan_directories(), ..Default::default() };
        self.scan_directory = self.settings.scan_directories.first().cloned();
        self.recursive_scan = false;
        self.settings_changed();
        self.refresh_storage();
        self.clear_cache();
    }

    pub fn open_data_folder(&mut self) {
        self.open_url(&paths::data_dir().to_string_lossy());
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
        game_info::forget(id);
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

    /// The services on this PC first, then the apps the user added.
    pub fn music_apps(&self) -> Vec<MusicAppEntry> {
        let added = &self.settings.music_apps;
        let youtube = self.youtube_app.clone().or_else(|| self.has_youtube_music().then(|| youtube::HOME.to_owned()));
        let found = [("Spotify", self.spotify_app.clone()), (youtube::NAME, youtube)];
        let found = found.into_iter().filter_map(|(name, target)| Some(MusicAppEntry { name: name.into(), executable_path: target? }));
        let new = |app: &MusicAppEntry| !added.iter().any(|a| service_of(&a.executable_path, &a.name) == service_of(&app.executable_path, &app.name));
        found.filter(new).chain(added.iter().cloned()).collect()
    }

    /// Installed as an app, or set up with playlists.
    pub fn has_youtube_music(&self) -> bool {
        self.youtube_app.is_some() || !self.settings.youtube_playlists.is_empty()
    }

    pub fn has_spotify(&self) -> bool {
        self.spotify_app.is_some() || self.music.status == spotify::Status::Connected
    }

    pub fn start_spotify(&mut self) {
        let is_it = |a: &MusicAppEntry| service_of(&a.executable_path, &a.name) == Service::Spotify;
        if let Some(index) = self.music_apps().iter().position(is_it) {
            self.launch_music_app(index);
        }
    }

    /// Opens it in the background and has it carry on playing.
    pub fn launch_music_app(&mut self, index: usize) {
        let Some(app) = self.music_apps().get(index).cloned().filter(|_| self.opening.is_none()) else { return };
        let service = service_of(&app.executable_path, &app.name);
        match shell::open(&app.executable_path, None, true) {
            Ok(_) => {
                self.opening = Some(Opening { name: app.name, service, since: Instant::now(), come_back: false });
                self.media.send(MediaCommand::Resume(app.executable_path, service));
            }
            Err(error) => self.show_error(format!("Couldn't launch \"{}\": {}", app.name, error.message())),
        }
    }

    /// Asks for a playlist's songs, once per session.
    pub fn look_up_songs(&mut self, playlist: &str) {
        if self.songs.contains_key(playlist) {
            return;
        }
        self.songs.insert(playlist.to_owned(), None);
        let (ui, id) = (self.ui.clone(), playlist.to_owned());
        self.downloads.run(move || {
            let songs = youtube::songs(&id).filter(|s| !s.is_empty()).map_or(Songs::Hidden, Songs::Found);
            ui.post(move |app| drop(app.model.songs.insert(id, Some(songs))));
        });
    }

    /// Work that waits for the network or the disk, off the UI thread.
    pub fn background(&self, work: impl FnOnce() + Send + 'static) {
        self.downloads.run(work);
    }

    /// Trailers have their own sound, so the music stops for them and carries on afterwards.
    pub fn hush(&mut self, on: bool) {
        let playing = self.now_playing.as_ref().is_some_and(|p| p.playing);
        if on && !self.hushed && playing {
            self.hushed = true;
            self.control_music(MediaCommand::TogglePlayPause);
        } else if !on && std::mem::take(&mut self.hushed) && !playing {
            self.control_music(MediaCommand::TogglePlayPause);
        }
    }

    pub fn play_on_youtube(&mut self, playlist: &str, song: Option<&str>) {
        if self.opening.is_some() {
            return;
        }
        // It opens in a window of its own, next to whatever plays now.
        self.media.send(MediaCommand::Pause);
        if !youtube::play(playlist, song) {
            return self.show_error("Couldn't open the browser.");
        }
        let service = Service::YouTubeMusic;
        self.opening = Some(Opening { name: youtube::NAME.into(), service, since: Instant::now(), come_back: true });
        self.media.send(MediaCommand::Resume(String::new(), service));
    }

    pub fn open_youtube_music(&mut self) {
        let opened = match &self.youtube_app {
            Some(app) => shell::open(app, None, false).is_ok(),
            None => youtube::open(youtube::HOME),
        };
        if !opened {
            self.show_error("Couldn't open YouTube Music.");
        }
    }

    /// Whether the app that was being opened plays now, and the launcher should come back to the front.
    fn music_arrived(&mut self) -> bool {
        let (Some(opening), Some(playing)) = (&self.opening, &self.now_playing) else { return false };
        let is_it = opening.service == Service::Other || opening.service == playing.service;
        if !is_it || (opening.come_back && (!playing.playing || opening.since.elapsed() < MUSIC_SETTLE)) {
            return false;
        }
        self.opening.take().is_some_and(|opening| opening.come_back)
    }

    fn follow_opening(&mut self) {
        if self.music_arrived() {
            return self.ui.post(App::show_launcher);
        }
        let Some(opening) = self.opening.take_if(|o| o.since.elapsed() >= MUSIC_TIMEOUT) else { return };
        if opening.come_back {
            self.ui.post(App::show_launcher);
            self.show_error("YouTube Music opened but didn't start by itself. Press play in its window. To skip that next time, allow music.youtube.com to autoplay in your browser.");
        } else {
            self.show_status(format!("{} is open, but nothing is playing in it yet.", opening.name));
        }
    }

    /// Presses a button of the player. Shown at once, before the player confirms it.
    pub fn control_music(&mut self, command: MediaCommand) {
        match &command {
            MediaCommand::TogglePlayPause => {
                if let Some(playing) = &mut self.now_playing {
                    if let Some(timeline) = &mut playing.timeline {
                        timeline.rebase(playing.playing);
                    }
                    playing.playing = !playing.playing;
                    self.wanted = Some((playing.playing, Instant::now()));
                }
            }
            MediaCommand::Next => self.skipped = Some((Instant::now(), true)),
            MediaCommand::Previous => self.skipped = Some((Instant::now(), false)),
            _ => {}
        }
        self.media.send(command);
    }

    /// Adds a YouTube Music playlist by its link. False if that isn't one.
    pub fn add_playlist(&mut self, link: &str) -> bool {
        let Some(id) = youtube::playlist_id(link) else {
            self.show_error("That isn't a playlist link. In YouTube Music, open the playlist, then Share and Copy link.");
            return false;
        };
        if id == youtube::liked().id || self.settings.youtube_playlists.iter().any(|p| p.id == id) {
            self.show_status("That playlist is already in the music panel.");
            return true;
        }
        self.adding_playlist = true;
        let ui = self.ui.clone();
        self.downloads.run(move || {
            let found = youtube::look_up(&id);
            ui.post(move |app| {
                let model = &mut app.model;
                model.adding_playlist = false;
                let playlist = match found {
                    youtube::Lookup::Found(playlist) => {
                        model.show_status(format!("Added \"{}\".", playlist.title));
                        playlist
                    }
                    youtube::Lookup::Hidden => {
                        model.show_status("Added without its name, since it is private. It plays if your browser is signed in to YouTube Music.");
                        SavedPlaylist { id, title: "Private playlist".into(), image: None }
                    }
                    youtube::Lookup::Offline => return model.show_error("Couldn't reach YouTube. Check your connection and try again."),
                };
                model.settings.youtube_playlists.push(playlist);
                model.settings_changed();
            });
        });
        true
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

    fn follow_connection(&self) {
        let ui = self.ui.clone();
        let _ = std::thread::Builder::new().name("connectivity".into()).spawn(move || {
            let mut known = connectivity::Connection::Other;
            loop {
                let connection = connectivity::current();
                if connection != known {
                    known = connection;
                    ui.post(move |app| app.model.connection = connection);
                }
                std::thread::sleep(connectivity::CHECK_INTERVAL);
            }
        });
    }
}

fn default_scan_directories() -> Vec<String> {
    standalone::program_files_dirs().iter().map(|d| d.to_string_lossy().into_owned()).collect()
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
    fn the_row_has_two_ends() {
        let mut l = library(3);
        assert!(!l.step_home(-1), "nothing before the first");
        assert!(l.step_home(1) && l.step_home(1));
        assert_eq!((l.selected, l.at_end), (Some(3), false));
        assert!(l.step_home(1) && l.at_end, "then the way to the library");
        assert!(!l.step_home(1));
        assert!(l.step_home(-1));
        assert_eq!((l.selected, l.at_end), (Some(3), false));
        assert!(l.jump_home(false) && !l.jump_home(false));
        assert_eq!(l.selected, Some(1));
        assert!(l.jump_home(true));
        l.cycle_home();
        assert_eq!(l.selected, Some(1), "by itself it starts over");
        assert!(!library(0).step_home(1) && !library(0).jump_home(true));
        library(0).cycle_home();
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
