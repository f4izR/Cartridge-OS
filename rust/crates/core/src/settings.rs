use serde::{Deserialize, Serialize};
use std::path::Path;

/// User settings, stored as JSON with the same property names the .NET app used.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct AppSettings {
    pub home_carousel_auto_cycle_enabled: bool,
    pub fullscreen_enabled: bool,
    pub home_show_all_games: bool,
    pub theme_accent_color1: String,
    pub theme_accent_color2: String,
    pub scan_directories: Vec<String>,
    pub storage_drive_letter: Option<String>,
    pub navigation_sound_enabled: bool,
    pub confirm_sound_enabled: bool,
    pub tab_switch_sound_enabled: bool,
    pub screen_saver_enabled: bool,
    pub screen_saver_inactivity_minutes: u32,
    /// Off: the launcher closes again when Windows starts it at sign-in.
    pub start_with_windows: bool,
    /// The controller's Guide or PS button opens the launcher from the desktop.
    pub home_button_opens: bool,
    /// Descriptions, updates, pictures and trailers for the selected game, from the web.
    pub game_pages_enabled: bool,
    /// The welcome tour was seen, or this is a file from before there was one.
    #[serde(default = "yes")]
    pub tour_done: bool,
    pub steam_grid_db_api_key_override: Option<String>,
    pub the_games_db_api_key_override: Option<String>,
    pub music_apps: Vec<MusicAppEntry>,
    /// Playlists for the music panel, added by their links.
    #[serde(rename = "YouTubePlaylists")]
    pub youtube_playlists: Vec<SavedPlaylist>,
    /// Whether the switch from the old blue default to pink has been made. Files from before it lack this.
    #[serde(default)]
    pub pink_default_applied: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct MusicAppEntry {
    pub name: String,
    pub executable_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SavedPlaylist {
    pub id: String,
    pub title: String,
    pub image: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            home_carousel_auto_cycle_enabled: true,
            fullscreen_enabled: true,
            home_show_all_games: true,
            theme_accent_color1: "#FF5C9E".into(),
            theme_accent_color2: "#D81F66".into(),
            scan_directories: Vec::new(),
            storage_drive_letter: None,
            navigation_sound_enabled: true,
            confirm_sound_enabled: true,
            tab_switch_sound_enabled: true,
            screen_saver_enabled: true,
            screen_saver_inactivity_minutes: 1,
            start_with_windows: true,
            home_button_opens: true,
            game_pages_enabled: true,
            tour_done: false,
            steam_grid_db_api_key_override: None,
            the_games_db_api_key_override: None,
            music_apps: Vec::new(),
            youtube_playlists: Vec::new(),
            pink_default_applied: true,
        }
    }
}

impl AppSettings {
    pub fn load() -> Self {
        Self::load_from(&crate::paths::settings())
    }

    /// A missing or corrupt file means defaults, never a crash.
    pub fn load_from(path: &Path) -> Self {
        let mut settings: Self = std::fs::read_to_string(path)
            .ok()
            .and_then(|json| serde_json::from_str(json.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default();
        settings.apply_pink_default();
        settings
    }

    /// Every older file names the blue that used to be the default, picked or not. Once only, so that blue
    /// can still be chosen afterwards.
    fn apply_pink_default(&mut self) {
        let is = |color: &str, old: &str| color.eq_ignore_ascii_case(old);
        if !self.pink_default_applied && is(&self.theme_accent_color1, "#51E7ED") && is(&self.theme_accent_color2, "#168DDC") {
            let default = Self::default();
            self.theme_accent_color1 = default.theme_accent_color1;
            self.theme_accent_color2 = default.theme_accent_color2;
        }
        self.pink_default_applied = true;
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&crate::paths::settings())
    }

    /// Writes a sibling temp file and renames it over the target, so a crash mid-write can't leave
    /// half a settings file behind.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, serde_json::to_vec(self)?)?;
        std::fs::rename(&temp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_file_written_by_the_dotnet_app() {
        let json = r##"{"HomeCarouselAutoCycleEnabled":false,"FullscreenEnabled":true,"HomeShowAllGames":true,
            "ThemeAccentColor1":"#B389F9","ThemeAccentColor2":"#6C3CE9","ScanDirectories":["C:\\Games"],
            "StorageDriveLetter":null,"ScreenSaverInactivityMinutes":10,"ScreenSaverVolume":1,
            "SteamGridDbApiKeyOverride":"abc","TheGamesDbApiKeyOverride":null,
            "MusicApps":[{"Name":"Spotify","ExecutablePath":"C:\\Spotify.exe"}]}"##;
        let s: AppSettings = serde_json::from_str(json).unwrap();
        assert!(!s.home_carousel_auto_cycle_enabled);
        assert_eq!(s.theme_accent_color1, "#B389F9");
        assert_eq!(s.scan_directories, ["C:\\Games"]);
        assert_eq!(s.screen_saver_inactivity_minutes, 10);
        assert!(s.start_with_windows, "starts with Windows as before");
        assert!(s.tour_done && !AppSettings::default().tour_done, "only new users get the tour");
        assert_eq!(s.steam_grid_db_api_key_override.as_deref(), Some("abc"));
        assert_eq!(s.music_apps[0].name, "Spotify");
        assert!(s.navigation_sound_enabled, "absent properties keep their defaults");
    }

    #[test]
    fn the_old_default_colour_changes_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let load = |json: &str| {
            std::fs::write(&path, json).unwrap();
            AppSettings::load_from(&path)
        };
        assert_eq!(load(r##"{"ThemeAccentColor1":"#51E7ED","ThemeAccentColor2":"#168DDC"}"##).theme_accent_color1, "#FF5C9E");
        assert_eq!(load(r##"{"ThemeAccentColor1":"#B389F9","ThemeAccentColor2":"#6C3CE9"}"##).theme_accent_color1, "#B389F9");

        let blue = AppSettings { theme_accent_color1: "#51E7ED".into(), theme_accent_color2: "#168DDC".into(), ..Default::default() };
        blue.save_to(&path).unwrap();
        assert_eq!(AppSettings::load_from(&path), blue, "blue chosen afterwards stays");
    }

    #[test]
    fn round_trips_and_survives_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("settings.json");
        assert_eq!(AppSettings::load_from(&path), AppSettings::default());

        let changed = AppSettings { start_with_windows: false, ..Default::default() };
        changed.save_to(&path).unwrap();
        changed.save_to(&path).unwrap();
        assert_eq!(AppSettings::load_from(&path), changed);
        assert!(std::fs::read_to_string(&path).unwrap().contains("\"TheGamesDbApiKeyOverride\""));

        std::fs::write(&path, "{ nope").unwrap();
        assert_eq!(AppSettings::load_from(&path), AppSettings::default());
    }
}
