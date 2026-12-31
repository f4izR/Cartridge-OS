use chrono::{DateTime, Utc};

/// One entry in the library. `executable_path` is a plain exe path, a `steam://rungameid/…` URI or a
/// `shell:appsFolder\…` target.
#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    pub id: i64,
    pub title: String,
    pub executable_path: String,
    pub artwork_path: Option<String>,
    pub launch_args: Option<String>,
    pub last_played_utc: Option<DateTime<Utc>>,
    pub total_playtime_minutes: i64,
    /// Wide banner for the Home background, downloaded the first time the game is selected.
    pub hero_image_path: Option<String>,
    /// User-picked Home background. Wins over `hero_image_path`.
    pub custom_background_path: Option<String>,
    /// Only consulted when "Show all games on Home" is off.
    pub include_in_home_carousel: bool,
}

impl Game {
    pub fn new(title: impl Into<String>, executable_path: impl Into<String>) -> Self {
        Self {
            id: 0,
            title: title.into(),
            executable_path: executable_path.into(),
            artwork_path: None,
            launch_args: None,
            last_played_utc: None,
            total_playtime_minutes: 0,
            hero_image_path: None,
            custom_background_path: None,
            include_in_home_carousel: true,
        }
    }

    pub fn steam_app_id(&self) -> Option<&str> {
        steam_app_id(&self.executable_path)
    }
}

pub const STEAM_URI_PREFIX: &str = "steam://rungameid/";

pub fn steam_app_id(executable_path: &str) -> Option<&str> {
    let head = executable_path.get(..STEAM_URI_PREFIX.len())?;
    head.eq_ignore_ascii_case(STEAM_URI_PREFIX)
        .then(|| &executable_path[STEAM_URI_PREFIX.len()..])
}
