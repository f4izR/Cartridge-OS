//! Downloads box art and wide still hero banners for games that have none locally. Steam games use Steam's
//! own CDN; everything else is matched by title, or by the folder it is
//! installed in, on SteamGridDB, then TheGamesDB. Each file is fetched once.

use crate::game_info;
use crate::models::Game;
use crate::paths;
use crate::scanning::names::{match_score, search_names};
use crate::settings::AppSettings;
use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};
use ureq::http::{Response, StatusCode};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body};

// Shipped with the app, as in the .NET version. Users can override either one in Settings > Artwork.
const STEAM_GRID_DB_KEY: &str = "c9fa5c51eeb057878f6ac31eb2cf80ad";
const THE_GAMES_DB_KEY: &str = "f75af6a40def2957555e427d83ecde8d2c43afd53d94bbe02edf34b7dca7b6c3";

const DEFAULT_COOLDOWN: Duration = Duration::from_secs(60);
const MAX_IMAGE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_CONCURRENT_DOWNLOADS: usize = 4;
/// How alike two names must be to be the same game for certain.
const SURE_MATCH: f32 = 0.75;

/// An HTTP client that trusts what Windows trusts and reports error statuses as responses.
pub fn http_agent(timeout: Duration) -> Agent {
    Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .tls_config(
            TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build(),
        )
        .user_agent("CartridgeOS")
        .build()
        .into()
}

static HTTP: LazyLock<Agent> = LazyLock::new(|| http_agent(Duration::from_secs(10)));
// Images can be tens of MB, so they get much longer than the API requests.
static IMAGES: LazyLock<Agent> = LazyLock::new(|| http_agent(Duration::from_secs(120)));
static SLOTS: (Mutex<usize>, Condvar) = (Mutex::new(MAX_CONCURRENT_DOWNLOADS), Condvar::new());
static COOLDOWNS: LazyLock<Mutex<HashMap<Source, Instant>>> = LazyLock::new(Default::default);

/// Holds one of the few download slots until dropped.
struct Slot;

impl Slot {
    fn acquire() -> Self {
        let mut free = SLOTS.1.wait_while(SLOTS.0.lock().unwrap(), |free| *free == 0).unwrap();
        *free -= 1;
        Slot
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        *SLOTS.0.lock().unwrap() += 1;
        SLOTS.1.notify_one();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Source {
    SteamGridDb,
    TheGamesDb,
}

impl Source {
    fn name(self) -> &'static str {
        match self {
            Source::SteamGridDb => "SteamGridDB",
            Source::TheGamesDb => "TheGamesDB",
        }
    }

    fn is_available(self) -> bool {
        COOLDOWNS.lock().unwrap().get(&self).is_none_or(|until| *until <= Instant::now())
    }

    fn cool_down(self, duration: Duration) {
        COOLDOWNS.lock().unwrap().insert(self, Instant::now() + duration);
    }
}

pub fn cache_dir() -> PathBuf {
    paths::artwork_cache().join("downloaded")
}

fn log(message: &str) {
    paths::append_log("artwork.log", message);
}

fn key<'a>(custom: &'a Option<String>, bundled: &'a str) -> &'a str {
    custom.as_deref().filter(|k| !k.trim().is_empty()).unwrap_or(bundled)
}

fn steam_cdn(id: &str, file: &str) -> String {
    format!("https://cdn.akamai.steamstatic.com/steam/apps/{id}/{file}")
}

/// Portrait box art. Returns the cached file's path, or `None` to keep the placeholder tile. Blocks.
pub fn fetch_box_art(game: &Game) -> Option<PathBuf> {
    let name = format!("{}_{}", sanitize(&game.title), game.id);
    let target = cache_dir().join(format!("{name}.jpg"));
    if let Some(id) = game.steam_app_id() {
        // The 2x cover is sharper; fall back to the old 600x900 one.
        let sharp = cache_dir().join(format!("{name}_2x.jpg"));
        for (url, dest) in [(steam_cdn(id, "library_600x900_2x.jpg"), &sharp), (steam_cdn(id, "library_600x900.jpg"), &target)] {
            if dest.exists() {
                return Some(dest.clone());
            }
            let _slot = Slot::acquire();
            if download(&game.title, &url, dest) {
                return Some(dest.clone());
            }
        }
    } else if target.exists() {
        return Some(target);
    }
    let _slot = Slot::acquire();
    // Steam's own pictures first, also for games from elsewhere: the keys for the other sites are shared by
    // everyone who uses this app.
    if game.steam_app_id().is_none() {
        if let Some(id) = game_info::steam_id(game) {
            if download(&game.title, &steam_cdn(&id.to_string(), "library_600x900_2x.jpg"), &target) {
                return Some(target);
            }
        }
    }
    let settings = AppSettings::load();
    let url = steam_grid_db_box_art(game, key(&settings.steam_grid_db_api_key_override, STEAM_GRID_DB_KEY))
        .or_else(|| {
            the_games_db_box_art(game, key(&settings.the_games_db_api_key_override, THE_GAMES_DB_KEY))
        });
    let Some(url) = url else {
        log(&format!("{}: no source URL found from any source", game.title));
        return None;
    };
    download(&game.title, &url, &target).then_some(target)
}

/// True for a Steam game still showing the old, smaller downloaded cover.
pub fn may_have_sharper_box_art(game: &Game) -> bool {
    let old = cache_dir().join(format!("{}_{}.jpg", sanitize(&game.title), game.id));
    game.steam_app_id().is_some() && game.artwork_path.as_deref() == Some(old.to_string_lossy().as_ref())
}

/// Sharp still banner for the Home background. Blocks.
pub fn fetch_hero(game: &Game) -> Option<PathBuf> {
    let base = format!("{}_{}_hero", sanitize(&game.title), game.id);
    let target = cache_dir().join(format!("{base}.jpg"));
    if target.exists() {
        return Some(target);
    }
    let steam_id = game.steam_app_id().map(str::to_owned).or_else(|| game_info::steam_id(game).map(|id| id.to_string()));
    let steam = |file: &str| steam_id.as_ref().map(|id| steam_cdn(id, file));
    // Each one is only asked for when the ones before it had nothing.
    let sources: [&dyn Fn() -> Option<String>; 3] =
        [&|| steam("library_hero_2x.jpg"), &|| steam_grid_db_hero(game), &|| steam("library_hero.jpg")];
    for url in sources.into_iter().filter_map(|source| source()) {
        if download(&game.title, &url, &target) {
            for ext in ["gif", "webp"] {
                let _ = std::fs::remove_file(cache_dir().join(format!("{base}.{ext}")));
            }
            return Some(target);
        }
    }
    None
}

/// SteamGridDB's best hero URL, or `None` on no match, cooldown, or error.
fn steam_grid_db_hero(game: &Game) -> Option<String> {
    if !Source::SteamGridDb.is_available() {
        log(&format!("{}: SteamGridDB is cooling down after a recent 429, skipping hero fetch", game.title));
        return None;
    }
    let settings = AppSettings::load();
    let api_key = key(&settings.steam_grid_db_api_key_override, STEAM_GRID_DB_KEY);
    let platform = match game.steam_app_id() {
        Some(id) => format!("steam/{id}"),
        None => format!("game/{}", steam_grid_db_game_id(game, api_key)?),
    };
    let heroes: GridList = steam_grid_db(
        &game.title,
        &format!("heroes/{platform}?dimensions=1920x620,3840x1240&types=static"),
        api_key,
    )?;
    let url = pick_hero(heroes);
    if url.is_none() {
        log(&format!("{}: SteamGridDB matched but has no hero image for {platform}", game.title));
    }
    url
}

/// Whether a path is an animated hero format saved in the download cache.
pub fn is_animated_download(path: &str) -> bool {
    let path = Path::new(path);
    path.starts_with(cache_dir())
        && path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("gif") || e.eq_ignore_ascii_case("webp"))
}

/// Deletes everything downloaded for a game that is being removed.
pub fn purge_downloads(title: &str, id: i64) {
    let base = format!("{}_{id}", sanitize(title));
    for name in [
        format!("{base}.jpg"),
        format!("{base}_2x.jpg"),
        format!("{base}_hero.jpg"),
        format!("{base}_hero.gif"),
        format!("{base}_hero.webp"),
    ] {
        let _ = std::fs::remove_file(cache_dir().join(name));
    }
}

/// The first 3840-wide hero, else the first of any size.
fn pick_hero(list: GridList) -> Option<String> {
    let grids = list.data.unwrap_or_default();
    let picked = grids.iter().find(|g| g.width.is_some_and(|w| w >= 3840)).or(grids.first())?;
    picked.url.clone()
}

fn download(title: &str, url: &str, target: &Path) -> bool {
    let result = IMAGES.get(url).call().map_err(|e| e.to_string()).and_then(|mut response| {
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()));
        }
        response.body_mut().with_config().limit(MAX_IMAGE_BYTES).read_to_vec().map_err(|e| e.to_string())
    });
    // Written beside the target and renamed, so an interrupted write is never mistaken for a cached image.
    let saved = result.and_then(|bytes| {
        let partial = target.with_extension("part");
        std::fs::create_dir_all(cache_dir())
            .and_then(|_| std::fs::write(&partial, &bytes))
            .and_then(|_| std::fs::rename(&partial, target))
            .map(|_| bytes.len())
            .map_err(|e| e.to_string())
    });
    match &saved {
        Ok(size) => log(&format!("{title}: saved {url} to {} ({size} bytes)", target.display())),
        Err(error) => log(&format!("{title}: download of {url} failed: {error}")),
    }
    saved.is_ok()
}

fn get_json<T: DeserializeOwned>(source: Source, title: &str, what: &str, url: &str, bearer: Option<&str>) -> Option<T> {
    if !source.is_available() {
        log(&format!("{title}: {} is cooling down after a recent 429, skipping", source.name()));
        return None;
    }
    let mut request = HTTP.get(url);
    if let Some(token) = bearer {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    let mut response = match request.call() {
        Ok(response) => response,
        Err(error) => {
            log(&format!("{title}: {} request failed: {error}", source.name()));
            return None;
        }
    };
    if response.status() == StatusCode::TOO_MANY_REQUESTS {
        let wait = retry_after(&response).unwrap_or(DEFAULT_COOLDOWN);
        source.cool_down(wait);
        log(&format!("{title}: {} returned 429 (rate-limited), backing off {}s", source.name(), wait.as_secs()));
        return None;
    }
    if !response.status().is_success() {
        log(&format!("{title}: {} {what} returned {}", source.name(), response.status()));
        return None;
    }
    let body = response.body_mut().read_to_vec().ok()?;
    match serde_json::from_slice(&body) {
        Ok(value) => Some(value),
        Err(error) => {
            log(&format!("{title}: {} {what} returned unexpected JSON: {error}", source.name()));
            None
        }
    }
}

/// `Retry-After` is either seconds or an HTTP date.
fn retry_after(response: &Response<Body>) -> Option<Duration> {
    parse_retry_after(response.headers().get("retry-after")?.to_str().ok()?, Utc::now())
}

fn parse_retry_after(value: &str, now: DateTime<Utc>) -> Option<Duration> {
    if let Ok(seconds) = value.trim().parse() {
        return Some(Duration::from_secs(seconds));
    }
    let date = DateTime::parse_from_rfc2822(value).ok()?;
    (date.with_timezone(&Utc) - now).to_std().ok()
}

fn steam_grid_db<T: DeserializeOwned>(title: &str, path: &str, api_key: &str) -> Option<T> {
    let what = path.split(['?', '/']).next().unwrap_or(path);
    let url = format!("https://www.steamgriddb.com/api/v2/{path}");
    get_json(Source::SteamGridDb, title, what, &url, Some(api_key))
}

/// Asks a site for each name the game might be known by, nearest first, and settles on the first one
/// it clearly recognises. Failing that, its best guess for the title itself.
fn find_game(game: &Game, search: impl Fn(&str) -> Option<Vec<Found>>) -> Option<i64> {
    let mut guess = None;
    for (i, name) in search_names(&game.title, &game.executable_path).iter().enumerate() {
        let found = search(name)?;
        let scored = found.iter().map(|f| (match_score(name, &f.name), f.id));
        // Of equally good ones the first wins, since sites list the likeliest first.
        if let Some((_, id)) = scored.filter(|(score, _)| *score >= SURE_MATCH).reduce(|a, b| if b.0 > a.0 { b } else { a }) {
            log(&format!("{}: found as \"{name}\"", game.title));
            return Some(id);
        }
        if i == 0 {
            guess = found.first().map(|f| f.id);
        }
    }
    if guess.is_none() {
        log(&format!("{}: search returned no matches", game.title));
    }
    guess
}

fn steam_grid_db_game_id(game: &Game, api_key: &str) -> Option<i64> {
    find_game(game, |name| {
        let list: FoundList = steam_grid_db(&game.title, &format!("search/autocomplete/{}", percent_encode(name)), api_key)?;
        Some(list.data.unwrap_or_default())
    })
}

fn steam_grid_db_box_art(game: &Game, api_key: &str) -> Option<String> {
    let title = &game.title;
    let id = steam_grid_db_game_id(game, api_key)?;
    let grids: GridList = steam_grid_db(title, &format!("grids/game/{id}?dimensions=600x900"), api_key)?;
    let url = grids.data.and_then(|d| d.into_iter().next()).and_then(|g| g.url);
    if url.is_none() {
        log(&format!("{title}: SteamGridDB matched game id {id} but it has no grid image"));
    }
    url
}

fn the_games_db_box_art(game: &Game, api_key: &str) -> Option<String> {
    let title = &game.title;
    let base = "https://api.thegamesdb.net/v1/Games";
    let id = find_game(game, |name| {
        let url = format!("{base}/ByGameName?apikey={api_key}&name={}", percent_encode(name));
        let list: TgdbSearch = get_json(Source::TheGamesDb, title, "ByGameName", &url, None)?;
        Some(list.data.and_then(|d| d.games).unwrap_or_default())
    })?;
    let images: TgdbImages = get_json(
        Source::TheGamesDb,
        title,
        "Games/Images",
        &format!("{base}/Images?apikey={api_key}&games_id={id}&filter%5Btype%5D=boxart"),
        None,
    )?;
    let url = front_box_art(images, id);
    if url.is_none() {
        log(&format!("{title}: matched game id {id} but it has no front boxart"));
    }
    url
}

fn front_box_art(images: TgdbImages, id: i64) -> Option<String> {
    let data = images.data?;
    let front = data.images?.remove(&id.to_string())?.into_iter().find(|i| {
        matches!(i.side.as_deref(), None | Some("front"))
    })?;
    Some(format!("{}{}", data.base_url?.large?, front.filename?))
}

/// Characters Windows refuses in file names become underscores.
fn sanitize(title: &str) -> String {
    title.chars().map(|c| if c < ' ' || r#""<>|:*?\/"#.contains(c) { '_' } else { c }).collect()
}

/// RFC 3986 percent-encoding of everything outside the unreserved set.
pub fn percent_encode(text: &str) -> String {
    text.bytes().fold(String::with_capacity(text.len()), |mut out, b| {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
        out
    })
}

#[derive(Deserialize)]
struct FoundList {
    data: Option<Vec<Found>>,
}

#[derive(Deserialize)]
struct Found {
    id: i64,
    #[serde(default, alias = "game_title")]
    name: String,
}

#[derive(Deserialize)]
struct GridList {
    data: Option<Vec<Grid>>,
}

#[derive(Deserialize)]
struct Grid {
    url: Option<String>,
    width: Option<u32>,
}

#[derive(Deserialize)]
struct TgdbSearch {
    data: Option<TgdbGames>,
}

#[derive(Deserialize)]
struct TgdbGames {
    games: Option<Vec<Found>>,
}

#[derive(Deserialize)]
struct TgdbImages {
    data: Option<TgdbImageData>,
}

#[derive(Deserialize)]
struct TgdbImageData {
    base_url: Option<TgdbBaseUrl>,
    images: Option<HashMap<String, Vec<TgdbImage>>>,
}

#[derive(Deserialize)]
struct TgdbBaseUrl {
    large: Option<String>,
}

#[derive(Deserialize)]
struct TgdbImage {
    filename: Option<String>,
    side: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn hero_prefers_widescreen() {
        let parse = |json| serde_json::from_str::<GridList>(json).unwrap();
        let mixed = parse(r#"{"data":[{"url":"a","width":1920},{"url":"b","width":3840}]}"#);
        assert_eq!(pick_hero(mixed).as_deref(), Some("b"));
        let small = parse(r#"{"data":[{"url":"a","width":1920},{"url":"b","width":1920}]}"#);
        assert_eq!(pick_hero(small).as_deref(), Some("a"));
        assert_eq!(pick_hero(parse(r#"{"data":[]}"#)), None);
        assert_eq!(pick_hero(parse(r#"{"success":false}"#)), None);
    }

    #[test]
    fn animated_downloads_are_detected() {
        let dir = cache_dir();
        assert!(is_animated_download(&dir.join("x_hero.GIF").to_string_lossy()));
        assert!(is_animated_download(&dir.join("x_hero.webp").to_string_lossy()));
        assert!(!is_animated_download(&dir.join("x_hero.jpg").to_string_lossy()));
        assert!(!is_animated_download(&std::env::temp_dir().join("x_hero.gif").to_string_lossy()));
    }

    #[test]
    fn the_games_db_front_cover() {
        let json = r#"{"data":{"base_url":{"large":"https://x/"},"images":{"7":[
            {"filename":"back.jpg","side":"back"},{"filename":"front.jpg","side":"front"}]}}}"#;
        let parse = || serde_json::from_str::<TgdbImages>(json).unwrap();
        assert_eq!(front_box_art(parse(), 7).as_deref(), Some("https://x/front.jpg"));
        assert_eq!(front_box_art(parse(), 8), None);
    }

    #[test]
    fn a_mangled_title_is_found_by_its_folder() {
        let found = |id, name: &str| Found { id, name: name.into() };
        let site = |name: &str| {
            Some(match name {
                "Assassin Creed Black Flag Resynced" => vec![
                    found(2, "Assassin's Creed IV: Black Flag"),
                    found(1, "Assassin's Creed Black Flag Resynced"),
                ],
                "Doom Thing" => vec![found(9, "DOOM: The Dark Ages")],
                _ => vec![],
            })
        };
        let game = Game::new("ACBlackFlag", r"D:\Zolim\Assassin Creed Black Flag Resynced\ACBlackFlag.exe");
        assert_eq!(find_game(&game, site), Some(1));
        assert_eq!(find_game(&Game::new("Doom Thing", r"D:\Games\d.exe"), site), Some(9), "a guess beats nothing");
        assert_eq!(find_game(&Game::new("Nope", r"D:\Games\n.exe"), site), None);
        assert_eq!(find_game(&game, |_| None), None);
    }

    #[test]
    fn retry_after_forms() {
        let now = Utc.with_ymd_and_hms(2026, 10, 21, 7, 28, 0).unwrap();
        assert_eq!(parse_retry_after("120", now), Some(Duration::from_secs(120)));
        assert_eq!(parse_retry_after("Wed, 21 Oct 2026 07:28:30 GMT", now), Some(Duration::from_secs(30)));
        assert_eq!(parse_retry_after("soon", now), None);
    }

    #[test]
    fn names_and_urls() {
        assert_eq!(sanitize("NieR: Automata™ / 2?"), "NieR_ Automata™ _ 2_");
        assert_eq!(percent_encode("Tom & Jerry é"), "Tom%20%26%20Jerry%20%C3%A9");
    }
}
