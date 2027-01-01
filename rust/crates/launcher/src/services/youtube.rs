//! YouTube Music: playlists the user saved by their links, and playing them in the app or browser they use.
//!
//! YouTube has nothing official that lets other apps control YouTube Music or read a listener's library
//! without Google reviewing the app first. What it does offer to anyone is a playlist's name and picture for
//! its link (oEmbed), and links that start playing when opened. This uses just those, so there is no sign-in.

use super::media::{service_of, Service};
use crate::platform::shell;
use cartridge_core::artwork::{http_agent, percent_encode};
use cartridge_core::settings::SavedPlaylist;
use cartridge_core::winutil::{registry_string, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const NAME: &str = "YouTube Music";
pub const HOME: &str = "https://music.youtube.com/";
/// The list of songs the listener liked. Every account has it, and it is always private.
const LIKED: &str = "LM";

/// The ID in a playlist's link, or an ID on its own.
pub fn playlist_id(text: &str) -> Option<String> {
    let text = text.trim();
    let id = match text.split_once("list=") {
        Some((before, after)) if before.contains("youtube.com/") || before.contains("youtu.be/") => after.split(['&', '#']).next()?,
        Some(_) => return None,
        None => text,
    };
    // Pages of the site put VL in front.
    let id = id.strip_prefix("VL").unwrap_or(id);
    let known = ["PL", "OL", "RD", "UU", "FL", "LL"].iter().any(|start| id.starts_with(start)) && id.len() >= 12;
    let clean = id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    ((known || id == LIKED) && clean).then(|| id.to_owned())
}

pub fn liked() -> SavedPlaylist {
    SavedPlaylist { id: LIKED.into(), title: "Liked Music".into(), image: None }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub image: String,
}

/// YouTube tells other programs about this many songs of a playlist.
pub const MOST_SONGS: usize = 15;

/// The first songs of a public playlist, from the feed YouTube has for it. `None` if it isn't public, or without
/// a connection. Blocks.
pub fn songs(playlist: &str) -> Option<Vec<Song>> {
    let agent = http_agent(Duration::from_secs(10));
    let mut response = agent.get(format!("https://www.youtube.com/feeds/videos.xml?playlist_id={playlist}")).call().ok()?;
    if !response.status().is_success() {
        return None;
    }
    Some(read_feed(&response.body_mut().read_to_string().ok()?))
}

fn read_feed(feed: &str) -> Vec<Song> {
    let between = |text: &str, from: &str, to: &str| Some(text.split_once(from)?.1.split_once(to)?.0.to_owned());
    let plain = |text: String| {
        let marks = [("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")];
        marks.iter().fold(text, |text, (mark, sign)| text.replace(mark, sign))
    };
    let read = |entry: &str| {
        let id = between(entry, "<yt:videoId>", "</yt:videoId>").filter(|id| is_video_id(id))?;
        Some(Song {
            title: plain(between(entry, "<title>", "</title>")?),
            artist: plain(between(entry, "<name>", "</name>").unwrap_or_default()).trim_end_matches(" - Topic").to_owned(),
            image: format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"),
            id,
        })
    };
    // The name of a deleted song is all that is left of it.
    feed.split("<entry>").skip(1).filter_map(read).filter(|s| s.title != "Private video" && s.title != "Deleted video").collect()
}

fn is_video_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[derive(Debug, PartialEq)]
pub enum Lookup {
    Found(SavedPlaylist),
    /// Private, or not there. YouTube doesn't say which.
    Hidden,
    Offline,
}

/// Asks YouTube for the playlist's name and picture. Blocks.
pub fn look_up(id: &str) -> Lookup {
    let page = format!("https://www.youtube.com/playlist?list={id}");
    let agent = http_agent(Duration::from_secs(10));
    let Ok(mut response) = agent.get(format!("https://www.youtube.com/oembed?format=json&url={}", percent_encode(&page))).call() else {
        return Lookup::Offline;
    };
    match response.status().as_u16() {
        200 => {}
        400..500 => return Lookup::Hidden,
        _ => return Lookup::Offline,
    }
    let answer: Value = response.body_mut().read_to_vec().ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    read_answer(id, &answer).map_or(Lookup::Hidden, Lookup::Found)
}

fn read_answer(id: &str, answer: &Value) -> Option<SavedPlaylist> {
    let title = answer["title"].as_str().filter(|t| !t.is_empty())?.to_owned();
    // The suggested size has black bars above and below.
    let image = answer["thumbnail_url"].as_str().map(|url| url.replace("/hqdefault.", "/mqdefault."));
    Some(SavedPlaylist { id: id.to_owned(), title, image })
}

/// The installed app, if there is one: a browser's "install this page as an app", or a desktop player.
pub fn installed() -> Option<String> {
    let menu = r"Microsoft\Windows\Start Menu\Programs";
    let folders = ["APPDATA", "ProgramData"].into_iter().filter_map(|v| std::env::var_os(v)).map(|v| PathBuf::from(v).join(menu));
    folders.into_iter().find_map(|folder| find_shortcut(&folder, 2)).map(|path| path.to_string_lossy().into_owned())
}

fn find_shortcut(folder: &Path, depth: u32) -> Option<PathBuf> {
    let entries: Vec<PathBuf> = std::fs::read_dir(folder).ok()?.flatten().map(|e| e.path()).collect();
    let is_it = |path: &&PathBuf| {
        let named = path.file_stem().is_some_and(|stem| service_of("", &stem.to_string_lossy()) == Service::YouTubeMusic);
        named && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
    };
    if let Some(found) = entries.iter().find(is_it) {
        return Some(found.clone());
    }
    entries.iter().filter(|path| depth > 0 && path.is_dir()).find_map(|path| find_shortcut(path, depth - 1))
}

/// Opens the playlist so that it starts playing, from this song on if there is one.
pub fn play(playlist: &str, song: Option<&str>) -> bool {
    let song = song.map(|id| format!("v={id}&")).unwrap_or_default();
    open(&format!("https://music.youtube.com/watch?{song}list={playlist}"))
}

/// In a small window of its own where the default browser can do that, which also lets Windows tell it from
/// other tabs. Otherwise as a normal page.
pub fn open(url: &str) -> bool {
    let window = default_browser().filter(|exe| has_app_windows(exe)).is_some_and(|exe| {
        shell::open(&exe, Some(&format!("--app=\"{url}\"")), false).is_ok()
    });
    window || shell::open(url, None, false).is_ok()
}

fn default_browser() -> Option<String> {
    let choice = r"SOFTWARE\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice";
    let program = registry_string(HKEY_CURRENT_USER, choice, "ProgId")?;
    let command = format!(r"SOFTWARE\Classes\{program}\shell\open\command");
    let command = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| registry_string(root, &command, ""))?;
    exe_of(&command).filter(|exe| Path::new(exe).is_file())
}

/// `"C:\…\chrome.exe" --single-argument %1`
fn exe_of(command: &str) -> Option<String> {
    let command = command.trim();
    let exe = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => command.split(' ').next()?,
    };
    (!exe.is_empty()).then(|| exe.to_owned())
}

fn has_app_windows(exe: &str) -> bool {
    let name = Path::new(exe).file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    ["chrome.exe", "msedge.exe", "brave.exe", "vivaldi.exe"].contains(&name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_the_playlist_in_a_link() {
        let id = Some("PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI".to_owned());
        for link in [
            "https://music.youtube.com/playlist?list=PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI&si=abc",
            " https://www.youtube.com/watch?v=x&list=PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI#t ",
            "https://music.youtube.com/browse/x?list=VLPLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI",
            "PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI",
        ] {
            assert_eq!(playlist_id(link), id, "{link}");
        }
        assert_eq!(playlist_id("https://music.youtube.com/playlist?list=LM").as_deref(), Some("LM"));
        for bad in ["", "hello", "https://evil.example/?list=PLFgquLnL59alCl_2TQvOiD5", "https://music.youtube.com/playlist?list=PL\" --bad-flag", "https://music.youtube.com/watch?v=abc"] {
            assert_eq!(playlist_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_what_youtube_says() {
        let answer = json!({ "title": "Mix", "thumbnail_url": "https://i.ytimg.com/vi/x/hqdefault.jpg" });
        let playlist = read_answer("PL1", &answer).unwrap();
        assert_eq!((playlist.title.as_str(), playlist.image.as_deref()), ("Mix", Some("https://i.ytimg.com/vi/x/mqdefault.jpg")));
        assert_eq!(read_answer("PL1", &Value::Null), None);
    }

    #[test]
    fn reads_the_songs() {
        let entry = |id: &str, title: &str| format!("<entry><id>x</id><yt:videoId>{id}</yt:videoId><title>{title}</title><author><name>Band &amp; Co - Topic</name></author></entry>");
        let feed = format!("<feed><title>List</title><author><name>Me</name></author>{}{}{}</feed>", entry("fOT0BUpITw8", "It&#39;s &quot;on&quot;"), entry("short", "x"), entry("aaaaaaaaaaa", "Private video"));
        let songs = read_feed(&feed);
        assert_eq!(songs.len(), 1);
        assert_eq!((songs[0].title.as_str(), songs[0].artist.as_str()), ("It's \"on\"", "Band & Co"));
        assert_eq!(songs[0].image, "https://i.ytimg.com/vi/fOT0BUpITw8/mqdefault.jpg");
        assert!(read_feed("").is_empty());
    }

    #[test]
    fn reads_browser_commands() {
        assert_eq!(exe_of(r#""C:\A B\chrome.exe" --single-argument %1"#).as_deref(), Some(r"C:\A B\chrome.exe"));
        assert_eq!(exe_of(r"C:\x\firefox.exe -url %1").as_deref(), Some(r"C:\x\firefox.exe"));
        assert!(has_app_windows(r"C:\A B\Chrome.exe") && !has_app_windows(r"C:\x\firefox.exe"));
    }
}
