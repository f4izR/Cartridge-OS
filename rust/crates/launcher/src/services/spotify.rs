//! The user's own Spotify playlists, recently played songs and search, through Spotify's Web API. What is
//! playing right now comes from Windows instead (see `media`) and needs none of this.
//!
//! Spotify only lets a personal app key serve a handful of people, so none can ship with the app: everyone
//! connects with a Client ID of their own. Signing in happens in the browser (authorization code with PKCE),
//! so no password ever passes through here.

use super::secrets::{self, challenge, random_text};
use super::artwork_cache;
use crate::app::UiHandle;
use crate::platform::shell;
use cartridge_core::artwork::{http_agent, percent_encode};
use cartridge_core::paths;
use egui::ColorImage;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use ureq::http::{Method, Response};
use ureq::{Agent, Body};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

pub const DASHBOARD: &str = "https://developer.spotify.com/dashboard";
/// What the user registers with Spotify. The port may differ when signing in, which Spotify allows for
/// addresses on this PC.
pub const REDIRECT: &str = "http://127.0.0.1:8888/callback";
const PORT: u16 = 8888;
const SCOPES: &str = "user-read-recently-played playlist-read-private playlist-read-collaborative \
                      user-read-playback-state user-modify-playback-state";
const ACCOUNTS: &str = "https://accounts.spotify.com";
const API: &str = "https://api.spotify.com/v1";
const STORE_APP: &str = "SpotifyAB.SpotifyMusic_zpdnekdrzrea0";

const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// How long Spotify gets to start before something can play in it.
const START_TIMEOUT: Duration = Duration::from_secs(20);
/// Where the sign-in is kept, encrypted.
const SAVED: &str = "spotify.dat";
const MAX_RECENT: usize = 6;
const MAX_COVER_BYTES: u64 = 8 * 1024 * 1024;
const COVER_SIZE: u32 = 112;

static HTTP: LazyLock<Agent> = LazyLock::new(|| http_agent(Duration::from_secs(15)));

/// A song or playlist that can be played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub title: String,
    pub subtitle: String,
    pub uri: String,
    pub image: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    NotConnected,
    /// Waiting for the user to finish in the browser.
    SigningIn,
    Connected,
}

/// What the music panel shows.
#[derive(Default)]
pub struct Music {
    pub status: Status,
    pub loading: bool,
    pub error: Option<String>,
    pub recent: Vec<Item>,
    pub playlists: Vec<Item>,
    /// The last search, and what it found once that is known.
    pub query: String,
    pub results: Option<Vec<Item>>,
}

enum Request {
    SignIn(String),
    /// Stop waiting for the browser.
    Cancel,
    SignOut,
    Load,
    Search(String),
    Play(String),
}

pub struct Spotify(Sender<Request>);

impl Spotify {
    pub fn start(ui: UiHandle) -> Self {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("spotify".into()).spawn(move || {
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED); // for opening the browser and Spotify
            }
            Worker { ui, requests: rx, account: secrets::load(SAVED), access: None }.run();
        });
        Self(tx)
    }

    pub fn sign_in(&self, client_id: &str) {
        let _ = self.0.send(Request::SignIn(client_id.trim().to_owned()));
    }

    pub fn cancel(&self) {
        let _ = self.0.send(Request::Cancel);
    }

    pub fn sign_out(&self) {
        let _ = self.0.send(Request::SignOut);
    }

    pub fn load(&self) {
        let _ = self.0.send(Request::Load);
    }

    pub fn search(&self, query: &str) {
        let _ = self.0.send(Request::Search(query.to_owned()));
    }

    pub fn play(&self, uri: &str) {
        let _ = self.0.send(Request::Play(uri.to_owned()));
    }
}

/// How to start Spotify, if it is on this PC.
pub fn installed() -> Option<String> {
    let folder = |variable: &str| std::env::var_os(variable).map(PathBuf::from);
    let desktop = folder("APPDATA")?.join(r"Spotify\Spotify.exe");
    if desktop.is_file() {
        return Some(desktop.to_string_lossy().into_owned());
    }
    let store = folder("LOCALAPPDATA")?.join("Packages").join(STORE_APP);
    store.is_dir().then(|| format!(r"shell:appsFolder\{STORE_APP}!Spotify"))
}

/// Client IDs are 32 letters and digits.
pub fn is_client_id(text: &str) -> bool {
    let text = text.trim();
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// A cover for the list. Blocks.
pub fn fetch_cover(url: &str) -> Option<ColorImage> {
    if !url.starts_with("https://") {
        return None;
    }
    let mut response = HTTP.get(url).call().ok().filter(|r| r.status().is_success())?;
    let bytes = response.body_mut().with_config().limit(MAX_COVER_BYTES).read_to_vec().ok()?;
    artwork_cache::square(&bytes, COVER_SIZE)
}

enum Error {
    /// Spotify no longer accepts the saved sign-in.
    SignedOut,
    Failed(String),
}

struct Worker {
    ui: UiHandle,
    requests: Receiver<Request>,
    account: Option<Account>,
    /// The access token and when to stop using it.
    access: Option<(String, Instant)>,
}

impl Worker {
    fn run(mut self) {
        if self.account.is_some() {
            self.show(|music| music.status = Status::Connected);
        }
        while let Ok(request) = self.requests.recv() {
            let result = match request {
                Request::SignIn(client_id) => self.sign_in(client_id),
                Request::Cancel => Ok(()),
                Request::SignOut => {
                    self.forget();
                    self.show(|music| *music = Music::default());
                    Ok(())
                }
                // Asked for whenever the panel opens, connected or not.
                Request::Load if self.account.is_none() => Ok(()),
                Request::Load => self.load(),
                Request::Search(query) => self.search(query),
                Request::Play(uri) => self.play(&uri),
            };
            match result {
                Ok(()) => {}
                Err(Error::SignedOut) => {
                    self.forget();
                    self.show(|music| {
                        *music = Music { error: Some("Spotify signed you out. Connect again to carry on.".into()), ..Default::default() }
                    });
                }
                Err(Error::Failed(message)) => {
                    paths::append_log("spotify.log", &message);
                    self.show(move |music| {
                        music.loading = false;
                        music.error = Some(message);
                    });
                }
            }
        }
    }

    fn show(&self, change: impl FnOnce(&mut Music) + Send + 'static) {
        self.ui.post(move |app| change(&mut app.model.music));
    }

    fn forget(&mut self) {
        self.account = None;
        self.access = None;
        secrets::forget(SAVED);
    }

    // --- Signing in ---

    fn sign_in(&mut self, client_id: String) -> Result<(), Error> {
        self.show(|music| {
            music.status = Status::SigningIn;
            music.error = None;
        });
        let result = self.authorize(client_id);
        let connected = matches!(result, Ok(true));
        self.show(move |music| music.status = if connected { Status::Connected } else { Status::NotConnected });
        if connected {
            self.ui.post(|app| app.show_launcher()); // back from the browser
            return self.load();
        }
        result.map(drop)
    }

    /// False if the user gave up.
    fn authorize(&mut self, client_id: String) -> Result<bool, Error> {
        let failed = |error: std::io::Error| Error::Failed(format!("Couldn't wait for the browser: {error}"));
        let listener = TcpListener::bind(("127.0.0.1", PORT)).or_else(|_| TcpListener::bind(("127.0.0.1", 0))).map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        let redirect = REDIRECT.replace(&PORT.to_string(), &port.to_string());
        let (verifier, state) = (random_text(), random_text());
        let url = format!(
            "{ACCOUNTS}/authorize?client_id={}&response_type=code&redirect_uri={}&state={state}&scope={}&code_challenge_method=S256&code_challenge={}",
            percent_encode(&client_id),
            percent_encode(&redirect),
            percent_encode(SCOPES),
            challenge(&verifier),
        );
        if shell::open(&url, None, false).is_err() {
            return Err(Error::Failed("Couldn't open the browser.".into()));
        }

        let deadline = Instant::now() + SIGN_IN_TIMEOUT;
        let code = loop {
            if Instant::now() > deadline {
                return Err(Error::Failed("Signing in took too long. Try again.".into()));
            }
            match self.requests.try_recv() {
                Ok(Request::Load | Request::Search(_) | Request::Play(_)) | Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Ok(_) | Err(_) => return Ok(false),
            }
            let Ok((stream, _)) = listener.accept() else {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            };
            // Browsers also ask for icons and such. Only Spotify's answer to this very request counts.
            match answer(stream, &state) {
                Some(Ok(code)) => break code,
                Some(Err(error)) if error == "access_denied" => return Ok(false),
                Some(Err(error)) => return Err(Error::Failed(format!("Spotify refused to sign in: {error}"))),
                None => {}
            }
        };
        let token = request_token(&[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect),
            ("client_id", &client_id),
            ("code_verifier", &verifier),
        ])?;
        let refresh_token = token.refresh_token.clone().ok_or_else(|| Error::Failed("Spotify's answer was incomplete.".into()))?;
        let account = Account { client_id, refresh_token };
        secrets::save(SAVED, &account);
        self.account = Some(account);
        self.access = Some(token.access());
        Ok(true)
    }

    fn access_token(&mut self) -> Result<String, Error> {
        if let Some((token, until)) = &self.access {
            if Instant::now() < *until {
                return Ok(token.clone());
            }
        }
        let account = self.account.as_mut().ok_or(Error::SignedOut)?;
        let token = request_token(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &account.refresh_token),
            ("client_id", &account.client_id),
        ])?;
        if let Some(new) = &token.refresh_token {
            account.refresh_token = new.clone();
            secrets::save(SAVED, account);
        }
        let access = token.access();
        self.access = Some(access.clone());
        Ok(access.0)
    }

    // --- Requests ---

    fn call(&mut self, method: Method, path: &str, body: Option<&Value>) -> Result<Value, Error> {
        for attempt in 0.. {
            let token = self.access_token()?;
            let bytes = body.map(|b| b.to_string()).unwrap_or_default();
            let request = ureq::http::Request::builder()
                .method(method.clone())
                .uri(format!("{API}{path}"))
                .header("Authorization", format!("Bearer {token}"))
                .header("Content-Type", "application/json");
            let sent = if method == Method::GET {
                request.body(()).map_err(ureq::Error::from).and_then(|r| HTTP.run(r))
            } else {
                request.body(bytes).map_err(ureq::Error::from).and_then(|r| HTTP.run(r))
            };
            let response = sent.map_err(offline)?;
            if response.status() == 401 {
                if attempt > 0 {
                    return Err(Error::SignedOut);
                }
                self.access = None;
                continue;
            }
            let (status, value) = read(response);
            return if (200..300).contains(&status) { Ok(value) } else { Err(Error::Failed(explain(status, &value))) };
        }
        unreachable!()
    }

    fn load(&mut self) -> Result<(), Error> {
        self.show(|music| {
            music.loading = true;
            music.error = None;
        });
        let recent = recent_tracks(&self.call(Method::GET, "/me/player/recently-played?limit=50", None)?);
        let playlists = playlists(&self.call(Method::GET, "/me/playlists?limit=50", None)?["items"]);
        self.show(move |music| {
            music.loading = false;
            music.recent = recent;
            music.playlists = playlists;
        });
        Ok(())
    }

    fn search(&mut self, query: String) -> Result<(), Error> {
        let path = format!("/search?type=track,playlist&limit=10&q={}", percent_encode(&query));
        let found = self.call(Method::GET, &path, None)?;
        let mut results: Vec<Item> = list(&found["tracks"]["items"]).filter_map(track).collect();
        results.extend(playlists(&found["playlists"]["items"]));
        self.show(move |music| {
            // The user may have typed on since.
            if music.query == query {
                music.error = None;
                music.results = Some(results);
            }
        });
        Ok(())
    }

    fn play(&mut self, uri: &str) -> Result<(), Error> {
        self.show(|music| music.error = None);
        let device = self.this_pc()?;
        let body = if uri.contains(":track:") { json!({ "uris": [uri] }) } else { json!({ "context_uri": uri }) };
        self.call(Method::PUT, &format!("/me/player/play?device_id={}", percent_encode(&device)), Some(&body)).map(drop)
    }

    /// The Spotify app on this PC, started if need be.
    fn this_pc(&mut self) -> Result<String, Error> {
        let name = std::env::var("COMPUTERNAME").unwrap_or_default();
        let deadline = Instant::now() + START_TIMEOUT;
        let mut started = false;
        loop {
            let devices = self.call(Method::GET, "/me/player/devices", None)?;
            if let Some(id) = pick_device(&devices, &name) {
                return Ok(id);
            }
            if !std::mem::replace(&mut started, true) {
                let opened = installed().is_some_and(|spotify| shell::open(&spotify, None, true).is_ok());
                if !opened {
                    return Err(Error::Failed("Spotify isn't installed on this PC.".into()));
                }
            }
            if Instant::now() > deadline {
                return Err(Error::Failed("Spotify didn't start in time. Try again in a moment.".into()));
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }
}

fn offline(error: ureq::Error) -> Error {
    Error::Failed(format!("Couldn't reach Spotify: {error}"))
}

fn read(mut response: Response<Body>) -> (u16, Value) {
    // Player commands answer with nothing at all.
    let body = response.body_mut().read_to_vec().unwrap_or_default();
    (response.status().as_u16(), serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn explain(status: u16, answer: &Value) -> String {
    let error = &answer["error"];
    match (status, error["reason"].as_str()) {
        (_, Some("PREMIUM_REQUIRED")) => "Spotify only lets Premium accounts pick songs from other apps.".into(),
        (429, _) => "Spotify wants a short break. Try again in a moment.".into(),
        (403, _) => format!("Spotify didn't allow that: {}", error["message"].as_str().unwrap_or("no reason given")),
        _ => format!("Spotify had a problem ({status}): {}", error["message"].as_str().unwrap_or("no reason given")),
    }
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    expires_in: u64,
}

impl Token {
    fn access(&self) -> (String, Instant) {
        (self.access_token.clone(), Instant::now() + Duration::from_secs(self.expires_in.saturating_sub(60)))
    }
}

fn request_token(form: &[(&str, &str)]) -> Result<Token, Error> {
    let response = HTTP.post(format!("{ACCOUNTS}/api/token")).send_form(form.iter().copied()).map_err(offline)?;
    let (status, answer) = read(response);
    if answer["error"] == "invalid_grant" && form[0].1 == "refresh_token" {
        return Err(Error::SignedOut);
    }
    if status != 200 {
        let reason = answer["error_description"].as_str().or(answer["error"].as_str()).unwrap_or("no reason given");
        return Err(Error::Failed(format!("Spotify refused to sign in ({status}): {reason}")));
    }
    serde_json::from_value(answer).map_err(|_| Error::Failed("Spotify's answer made no sense.".into()))
}

/// Serves one browser request. `Some` with the code or error if it was Spotify sending the user back.
fn answer(mut stream: TcpStream, state: &str) -> Option<Result<String, String>> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut request = [0u8; 8192];
    let mut length = 0;
    while length < request.len() && !request[..length].contains(&b'\n') {
        match stream.read(&mut request[length..]) {
            Ok(read) if read > 0 => length += read,
            _ => break,
        }
    }
    let line = String::from_utf8_lossy(&request[..length]);
    let result = callback(line.lines().next().unwrap_or_default(), state);
    let (status, text) = match &result {
        Some(Ok(_)) => ("200 OK", "Spotify is connected. You can close this page and go back to Cartridge OS."),
        Some(Err(_)) => ("200 OK", "Spotify wasn't connected. You can close this page and try again in Cartridge OS."),
        None => ("404 Not Found", "Nothing here."),
    };
    let page = format!(
        "<!doctype html><meta charset=utf-8><title>Cartridge OS</title><body style=\"font:20px 'Segoe UI',sans-serif;background:#0d1016;color:#fbfbfb;display:grid;place-items:center;height:90vh\"><p>{text}"
    );
    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
    result
}

/// `GET /callback?code=…&state=… HTTP/1.1`
fn callback(request_line: &str, state: &str) -> Option<Result<String, String>> {
    let query = request_line.strip_prefix("GET /callback?")?.split(' ').next()?;
    let value = |name: &str| query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('=')).map(decode);
    if value("state")? != state {
        return None;
    }
    value("code").map(Ok).or_else(|| value("error").map(Err))
}

fn decode(text: &str) -> String {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        let hex = (b == b'%').then(|| [bytes.next(), bytes.next()]);
        out.push(match hex {
            Some([Some(a), Some(b)]) => {
                let digit = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
                digit(a) * 16 + digit(b)
            }
            Some(_) => break,
            None if b == b'+' => b' ',
            None => b,
        });
    }
    String::from_utf8_lossy(&out).into_owned()
}

// --- Reading answers ---

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten().filter(|v| !v.is_null())
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// Images come largest first. The smallest one that is still sharp in a list will do.
fn small_image(images: &Value) -> Option<String> {
    let all: Vec<&Value> = list(images).collect();
    let sharp = all.iter().rev().find(|i| i["width"].as_u64().is_some_and(|w| w >= COVER_SIZE as u64));
    sharp.or(all.first())?["url"].as_str().map(str::to_owned)
}

fn track(value: &Value) -> Option<Item> {
    let artists: Vec<String> = list(&value["artists"]).map(|a| text(&a["name"])).collect();
    Some(Item {
        title: text(&value["name"]),
        subtitle: artists.join(", "),
        uri: value["uri"].as_str()?.to_owned(),
        image: small_image(&value["album"]["images"]),
    })
}

fn playlists(items: &Value) -> Vec<Item> {
    list(items)
        .filter_map(|p| {
            let owner = text(&p["owner"]["display_name"]);
            Some(Item {
                title: text(&p["name"]),
                subtitle: if owner.is_empty() { "Playlist".into() } else { format!("Playlist · {owner}") },
                uri: p["uri"].as_str()?.to_owned(),
                image: small_image(&p["images"]),
            })
        })
        .collect()
}

fn recent_tracks(answer: &Value) -> Vec<Item> {
    let mut tracks: Vec<Item> = Vec::new();
    for item in list(&answer["items"]).filter_map(|i| track(&i["track"])) {
        if tracks.len() < MAX_RECENT && !tracks.iter().any(|t| t.uri == item.uri) {
            tracks.push(item);
        }
    }
    tracks
}

/// This PC by name, or else a computer that is already playing. Never a phone or speaker elsewhere.
fn pick_device(answer: &Value, computer: &str) -> Option<String> {
    let computers: Vec<&Value> = list(&answer["devices"])
        .filter(|d| d["type"].as_str().is_some_and(|t| t.eq_ignore_ascii_case("computer")) && d["is_restricted"] != true)
        .collect();
    let named = computers.iter().find(|d| d["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(computer)));
    named.or_else(|| computers.iter().find(|d| d["is_active"] == true))?["id"].as_str().map(str::to_owned)
}

#[derive(Serialize, Deserialize)]
struct Account {
    client_id: String,
    refresh_token: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_callback_counts() {
        assert_eq!(callback("GET /callback?code=a%2Fb&state=s HTTP/1.1", "s"), Some(Ok("a/b".into())));
        assert_eq!(callback("GET /callback?error=access_denied&state=s HTTP/1.1", "s"), Some(Err("access_denied".into())));
        assert_eq!(callback("GET /callback?code=a&state=other HTTP/1.1", "s"), None);
        assert_eq!(callback("GET /callback?code=a HTTP/1.1", "s"), None);
        assert_eq!(callback("GET /favicon.ico HTTP/1.1", "s"), None);
        assert_eq!(decode("a+b%C3%A9%"), "a bé");
    }

    #[test]
    fn the_browser_gets_an_answer() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let browser = std::thread::spawn(move || {
            let mut stream = TcpStream::connect(address).unwrap();
            stream.write_all(b"GET /callback?code=xyz&state=s HTTP/1.1\r\n").unwrap();
            let mut page = String::new();
            stream.read_to_string(&mut page).unwrap();
            page
        });
        assert_eq!(answer(listener.accept().unwrap().0, "s"), Some(Ok("xyz".into())));
        assert!(browser.join().unwrap().contains("Spotify is connected"));
    }

    #[test]
    fn reads_songs_and_playlists() {
        let song = |n: u32| json!({ "track": { "name": format!("Song {n}"), "uri": format!("spotify:track:{n}"),
            "artists": [{ "name": "A" }, { "name": "B" }],
            "album": { "images": [{ "url": "big", "width": 640 }, { "url": "mid", "width": 300 }, { "url": "tiny", "width": 64 }] } } });
        let answer = json!({ "items": [song(1), song(1), song(2), song(3), song(4), song(5), song(6), song(7)] });
        let recent = recent_tracks(&answer);
        assert_eq!(recent.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Song 1", "Song 2", "Song 3", "Song 4", "Song 5", "Song 6"]);
        assert_eq!((recent[0].subtitle.as_str(), recent[0].image.as_deref()), ("A, B", Some("mid")));

        // Search results have gaps, and playlists may have no picture or no sizes.
        let found = playlists(&json!([null, { "name": "Mix", "uri": "spotify:playlist:1", "images": null, "owner": {} },
            { "name": "Gym", "uri": "spotify:playlist:2", "images": [{ "url": "x", "width": null }], "owner": { "display_name": "Me" } }]));
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].subtitle.as_str(), found[0].image.as_deref()), ("Playlist", None));
        assert_eq!((found[1].subtitle.as_str(), found[1].image.as_deref()), ("Playlist · Me", Some("x")));
        assert!(recent_tracks(&Value::Null).is_empty());
    }

    #[test]
    fn plays_on_this_pc_only() {
        let device = |id: &str, name: &str, kind: &str, active: bool| json!({ "id": id, "name": name, "type": kind, "is_active": active, "is_restricted": false });
        let devices = json!({ "devices": [device("p", "Phone", "Smartphone", true), device("o", "OTHER", "Computer", true), device("m", "MYPC", "Computer", false)] });
        assert_eq!(pick_device(&devices, "mypc").as_deref(), Some("m"));
        assert_eq!(pick_device(&devices, "gone").as_deref(), Some("o"));
        assert_eq!(pick_device(&json!({ "devices": [device("p", "Phone", "Smartphone", true)] }), "mypc"), None);
    }

    #[test]
    fn client_ids() {
        assert!(is_client_id(" 0123456789abcdef0123456789abcdef "));
        assert!(!is_client_id("0123"));
        assert!(!is_client_id("0123456789abcdef0123456789abcde/"));
    }
}
