//! What a game is about, its pictures and trailers, and what its developer has announced lately. All of it
//! from Steam's public store pages, which need no account, whichever store the game was bought in. Games
//! Steam doesn't have get a description from Wikipedia.

use crate::artwork::{http_agent, percent_encode};
use crate::models::Game;
use crate::paths;
use crate::scanning::names::{match_score, search_names};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;
use ureq::Agent;

/// How alike two names must be to be the same game for certain.
const SURE_MATCH: f32 = 0.75;
const KEEP: i64 = 7 * 24 * 3600;
/// A game that wasn't found is looked for again after this long.
const KEEP_NOTHING: i64 = 24 * 3600;
const MAX_SCREENSHOTS: usize = 12;
const MAX_TRAILERS: usize = 4;
const MAX_NEWS: usize = 6;

static HTTP: LazyLock<Agent> = LazyLock::new(|| http_agent(Duration::from_secs(12)));

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct GameInfo {
    pub steam_id: Option<u32>,
    pub name: String,
    pub about: String,
    pub genres: Vec<String>,
    pub developer: Option<String>,
    pub released: Option<String>,
    pub trailers: Vec<Trailer>,
    pub screenshots: Vec<Screenshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trailer {
    pub title: String,
    pub picture: String,
    /// An HLS playlist.
    pub stream: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Screenshot {
    pub small: String,
    pub full: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct News {
    pub title: String,
    /// Seconds since 1970.
    pub date: i64,
    pub text: String,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    title: String,
    at: i64,
    info: Option<GameInfo>,
}

pub fn folder() -> PathBuf {
    paths::data_dir().join("GameInfo")
}

fn file(id: i64) -> PathBuf {
    folder().join(format!("{id}.json"))
}

pub fn forget(id: i64) {
    let _ = std::fs::remove_file(file(id));
}

/// Kept on disk for a week. Without a connection an older copy has to do. Blocks.
pub fn look_up(game: &Game) -> Option<GameInfo> {
    let saved = std::fs::read(file(game.id)).ok().and_then(|json| serde_json::from_slice::<Saved>(&json).ok());
    let saved = saved.filter(|s| s.title == game.title);
    let now = Utc::now().timestamp();
    if let Some(saved) = &saved {
        let keep = if saved.info.is_some() { KEEP } else { KEEP_NOTHING };
        if (0..keep).contains(&(now - saved.at)) {
            return saved.info.clone();
        }
    }
    let Ok(info) = fetch(game) else { return saved?.info };
    let file = file(game.id);
    let _ = file.parent().map(std::fs::create_dir_all);
    if let Ok(json) = serde_json::to_vec(&Saved { title: game.title.clone(), at: now, info: info.clone() }) {
        let _ = std::fs::write(file, json);
    }
    info
}

/// No answer, as opposed to an answer without the game in it.
#[derive(Debug)]
struct Offline;

fn get(url: &str) -> Result<Value, Offline> {
    let mut response = HTTP.get(url).call().map_err(|_| Offline)?;
    if response.status().as_u16() == 404 {
        return Ok(Value::Null);
    }
    if !response.status().is_success() {
        return Err(Offline);
    }
    let body = response.body_mut().read_to_vec().map_err(|_| Offline)?;
    Ok(serde_json::from_slice(&body).unwrap_or_default())
}

fn fetch(game: &Game) -> Result<Option<GameInfo>, Offline> {
    let id = match game.steam_app_id().and_then(|id| id.parse().ok()) {
        Some(id) => Some(id),
        None => steam_id_by_name(game)?,
    };
    if let Some(id) = id {
        let answer = get(&format!("https://store.steampowered.com/api/appdetails?appids={id}&l=english"))?;
        if let Some(info) = read_store_page(id, &answer) {
            return Ok(Some(info));
        }
    }
    for name in search_names(&game.title, &game.executable_path).iter().take(2) {
        for page in [format!("{name} (video game)"), name.clone()] {
            let answer = get(&format!("https://en.wikipedia.org/api/rest_v1/page/summary/{}", percent_encode(&page)))?;
            if let Some(info) = read_wikipedia(&answer) {
                return Ok(Some(info));
            }
        }
    }
    Ok(None)
}

/// The same game on Steam, if it is there for certain. Blocks.
pub fn steam_id(game: &Game) -> Option<u32> {
    steam_id_by_name(game).ok().flatten()
}

fn steam_id_by_name(game: &Game) -> Result<Option<u32>, Offline> {
    for name in search_names(&game.title, &game.executable_path) {
        let answer = get(&format!("https://store.steampowered.com/api/storesearch/?cc=us&l=en&term={}", percent_encode(&name)))?;
        if let Some(id) = best_match(&name, &answer) {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// Of equally good ones the first wins, since the likeliest come first.
fn best_match(name: &str, answer: &Value) -> Option<u32> {
    let scored = list(&answer["items"]).filter_map(|i| Some((match_score(name, i["name"].as_str()?), i["id"].as_u64()? as u32)));
    scored.filter(|(score, _)| *score >= SURE_MATCH).reduce(|a, b| if b.0 > a.0 { b } else { a }).map(|(_, id)| id)
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn text(value: &Value) -> String {
    unescape(value.as_str().unwrap_or_default())
}

fn read_store_page(id: u32, answer: &Value) -> Option<GameInfo> {
    let data = &answer[id.to_string()]["data"];
    let about = text(&data["short_description"]);
    let trailers = list(&data["movies"]).filter_map(|m| {
        Some(Trailer { title: text(&m["name"]), picture: m["thumbnail"].as_str()?.to_owned(), stream: m["hls_h264"].as_str()?.to_owned() })
    });
    let screenshots = list(&data["screenshots"])
        .filter_map(|s| Some(Screenshot { small: s["path_thumbnail"].as_str()?.to_owned(), full: s["path_full"].as_str()?.to_owned() }));
    Some(GameInfo {
        steam_id: Some(id),
        name: data["name"].as_str().map(unescape)?,
        about,
        genres: list(&data["genres"]).map(|g| text(&g["description"])).filter(|g| !g.is_empty()).take(3).collect(),
        developer: list(&data["developers"]).next().map(text),
        released: data["release_date"]["date"].as_str().filter(|d| !d.is_empty()).map(str::to_owned),
        trailers: trailers.take(MAX_TRAILERS).collect(),
        screenshots: screenshots.take(MAX_SCREENSHOTS).collect(),
    })
}

/// Only pages that say they are about a game: many share their name with something else.
fn read_wikipedia(answer: &Value) -> Option<GameInfo> {
    let is_game = answer["type"] == "standard" && answer["description"].as_str()?.to_lowercase().contains("game");
    let about = answer["extract"].as_str().filter(|t| !t.is_empty() && is_game)?;
    Some(GameInfo { name: text(&answer["title"]), about: about.to_owned(), ..Default::default() })
}

/// The developer's own announcements, newest first. `None` without an answer. Blocks.
pub fn news(steam_id: u32) -> Option<Vec<News>> {
    let url = format!(
        "https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/?appid={steam_id}&count={MAX_NEWS}&maxlength=0&feeds=steam_community_announcements&format=json"
    );
    Some(read_news(&get(&url).ok()?))
}

fn read_news(answer: &Value) -> Vec<News> {
    list(&answer["appnews"]["newsitems"])
        .map(|n| News { title: text(&n["title"]), date: n["date"].as_i64().unwrap_or(0), text: plain(n["contents"].as_str().unwrap_or_default()) })
        .filter(|n| !n.title.is_empty())
        .collect()
}

fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    [("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&nbsp;", " "), ("&amp;", "&")]
        .iter()
        .fold(text.to_owned(), |text, (from, to)| text.replace(from, to))
}

/// Steam's posts as plain text: their tags become line breaks and bullets, or go.
fn plain(post: &str) -> String {
    let mut out = String::new();
    let mut rest = post;
    while let Some(start) = rest.find(['[', '<']) {
        out.push_str(&rest[..start]);
        let close = if rest.as_bytes()[start] == b'[' { ']' } else { '>' };
        let Some(length) = rest[start..].find(close) else {
            rest = &rest[start..];
            break;
        };
        let tag = &rest[start + 1..start + length];
        rest = &rest[start + length + 1..];
        let name = tag.trim_start_matches('/').split(['=', ' ', '/']).next().unwrap_or_default();
        // Shouting in brackets is the writer's own, as in [HEROES].
        let is_tag = name == "*" || (!name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()));
        if !is_tag {
            out.push_str(&format!("{}{tag}{close}", if close == ']' { '[' } else { '<' }));
            continue;
        }
        match (tag.starts_with('/'), name) {
            (false, "*" | "li") => out.push_str("\n•  "),
            (false, "img" | "previewyoutube" | "video" | "dynamiclink" | "carousel") => {
                // Nothing in between is meant to be read.
                let end = format!("[/{name}]");
                if let Some(at) = rest.find(&end) {
                    rest = &rest[at + end.len()..];
                }
            }
            (true, "h1" | "h2" | "h3" | "h4" | "h5") => out.push_str("\n\n"),
            (false, "h1" | "h2" | "h3" | "h4" | "h5") => out.push_str("\n\n"),
            (true, "p" | "list" | "ul" | "ol" | "tr") | (false, "br") => out.push('\n'),
            _ => {}
        }
    }
    out.push_str(rest);
    tidy(&unescape(&out))
}

/// No spaces at the ends of lines, at most one empty line in a row, and no bullets left standing alone.
fn tidy(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            // The gap after a bullet belongs to the text that follows it.
            if lines.last().is_some_and(|l| !l.is_empty() && l != "•") {
                lines.push(String::new());
            }
        } else if let Some(bullet) = lines.last_mut().filter(|l| *l == "•") {
            *bullet = format!("•  {line}");
        } else {
            // One list, not one paragraph per point.
            let in_list = line.starts_with('•') && lines.len() > 1 && lines[lines.len() - 2].starts_with('•');
            if in_list && lines.last().is_some_and(String::is_empty) {
                lines.pop();
            }
            lines.push(line.strip_prefix("• ").map_or(line.clone(), |rest| format!("•  {rest}")));
        }
    }
    lines.retain(|l| l != "•");
    lines.join("\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_store_page() {
        let answer = json!({ "7": { "success": true, "data": {
            "name": "Tom &amp; Jerry", "short_description": "Cat &quot;chases&quot; mouse.",
            "genres": [{ "description": "Action" }, { "description": "Racing" }], "developers": ["A", "B"],
            "release_date": { "date": "5 Dec, 2024" },
            "screenshots": [{ "path_thumbnail": "s", "path_full": "f" }, { "path_thumbnail": "only" }],
            "movies": [{ "name": "Launch", "thumbnail": "t", "hls_h264": "x.m3u8" }, { "name": "old", "thumbnail": "t" }] } } });
        let info = read_store_page(7, &answer).unwrap();
        assert_eq!((info.name.as_str(), info.about.as_str()), ("Tom & Jerry", "Cat \"chases\" mouse."));
        assert_eq!((info.genres.len(), info.developer.as_deref(), info.released.as_deref()), (2, Some("A"), Some("5 Dec, 2024")));
        assert_eq!((info.screenshots.len(), info.trailers.len()), (1, 1));
        assert_eq!(read_store_page(8, &json!({ "8": { "success": false } })), None);
    }

    #[test]
    fn only_a_sure_match_counts() {
        let answer = json!({ "items": [{ "id": 1, "name": "Assassin's Creed Black Flag Resynced" },
            { "id": 2, "name": "Assassin's Creed Black Flag Resynced - Map Pack" }] });
        assert_eq!(best_match("Assassin Creed Black Flag Resynced", &answer), Some(1));
        assert_eq!(best_match("VALORANT", &answer), None);
    }

    #[test]
    fn wikipedia_pages_have_to_be_about_a_game() {
        let page = |about: &str| json!({ "type": "standard", "title": "Portal", "description": about, "extract": "Text." });
        assert!(read_wikipedia(&page("2007 video game")).is_some());
        assert_eq!(read_wikipedia(&page("Opening in a wall")), None);
        assert_eq!(read_wikipedia(&Value::Null), None);
    }

    #[test]
    fn posts_become_readable() {
        let post = "[p]Hello &amp; welcome[/p][img src=\"{X}/a.jpg\"][/img][h2][b]New[/b][/h2][list][*][p]One[/p][/*][*][p]Two  [url=\"https://x\"]here[/url][/p][/*][/list][p][HEROES] stay[/p]";
        assert_eq!(plain(post), "Hello & welcome\n\nNew\n\n•  One\n•  Two here\n\n[HEROES] stay");
        assert_eq!(plain("a < b and c [1"), "a < b and c [1");
        assert_eq!(plain("<p>Hi</p><br />there"), "Hi\n\nthere");
    }

    #[test]
    fn reads_news() {
        let news = read_news(&json!({ "appnews": { "newsitems": [{ "title": "Patch", "date": 5, "contents": "[p]Fixes[/p]" }, { "title": "" }] } }));
        assert_eq!(news, [News { title: "Patch".into(), date: 5, text: "Fixes".into() }]);
        assert!(read_news(&Value::Null).is_empty());
    }
}
