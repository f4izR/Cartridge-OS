//! Voice channels in the Discord app that is already running: which servers and channels there are, who is
//! in them, joining, leaving and muting. Discord does all the talking itself; this only tells it what to do,
//! over the same local pipe as Rich Presence. Nothing connects until the user has allowed it from the panel
//! once. From then on it stays connected, so that Home can show the call they are in.

use super::discord::{open_pipe, receive_frame, send, CLIENT_ID};
use super::secrets::{self, challenge, random_text};
use crate::app::UiHandle;
use crate::platform::shell;
use cartridge_core::artwork::http_agent;
use cartridge_core::paths;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fs::File;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::LazyLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ureq::Agent;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Pipes::PeekNamedPipe;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

const LOG: &str = "discord.log";
const SAVED: &str = "discord.dat";
const TOKEN_URL: &str = "https://discord.com/api/oauth2/token";
const SCOPES: [&str; 4] = ["identify", "rpc", "rpc.voice.read", "rpc.voice.write"];
const VOICE_CHANNEL: u64 = 2;
/// Discord's answer when asked to join while already in another call.
const ALREADY_IN_CALL: i64 = 5003;

const POLL: Duration = Duration::from_millis(100);
const REPLY_TIMEOUT: Duration = Duration::from_secs(10);
const PERMISSION_TIMEOUT: Duration = Duration::from_secs(3 * 60);
const START_TIMEOUT: Duration = Duration::from_secs(60);
/// How often to see whether Discord is running by now.
const RECONNECT: Duration = Duration::from_secs(15);

static HTTP: LazyLock<Agent> = LazyLock::new(|| http_agent(Duration::from_secs(15)));

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Channel {
    pub id: String,
    pub server: Option<String>,
    pub name: String,
    pub members: Vec<Member>,
    position: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    pub muted: bool,
    pub deafened: bool,
    pub speaking: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub channel: Channel,
    pub server: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Connecting,
    NotRunning,
    Starting,
    /// The user hasn't allowed it in Discord yet.
    NeedsPermission,
    /// Discord is asking them right now.
    Asking,
    Ready,
}

/// What the panel shows.
#[derive(Default)]
pub struct Voice {
    pub status: Status,
    pub error: Option<String>,
    pub servers: Vec<Server>,
    /// The server whose channels are listed, and those once known.
    pub open: Option<(String, Option<Vec<Channel>>)>,
    pub current: Option<Call>,
    pub muted: bool,
    pub deafened: bool,
    /// The channel the user picked while in another one, until they confirm.
    pub switch_to: Option<Channel>,
}

enum Request {
    Open,
    StartDiscord,
    AskPermission,
    Cancel,
    ShowServer(String),
    Join { channel: Channel, leave_other: bool },
    Leave,
    Mute(bool),
    Deafen(bool),
    SignOut,
}

pub struct DiscordVoice(Sender<Request>);

impl DiscordVoice {
    pub fn start(ui: UiHandle) -> Self {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("discord voice".into()).spawn(move || {
            unsafe {
                let _ = RoInitialize(RO_INIT_MULTITHREADED); // for starting Discord
            }
            Worker { ui, requests: rx, pipe: None, ready: false, call: None }.run();
        });
        Self(tx)
    }

    fn send(&self, request: Request) {
        let _ = self.0.send(request);
    }

    /// The panel opened: connect, or catch up.
    pub fn open(&self) {
        self.send(Request::Open);
    }

    pub fn start_discord(&self) {
        self.send(Request::StartDiscord);
    }

    pub fn ask_permission(&self) {
        self.send(Request::AskPermission);
    }

    pub fn cancel(&self) {
        self.send(Request::Cancel);
    }

    pub fn show_server(&self, id: &str) {
        self.send(Request::ShowServer(id.to_owned()));
    }

    /// `leave_other` only once the user agreed to leave the call they are in.
    pub fn join(&self, channel: &Channel, leave_other: bool) {
        self.send(Request::Join { channel: channel.clone(), leave_other });
    }

    pub fn leave(&self) {
        self.send(Request::Leave);
    }

    pub fn mute(&self, on: bool) {
        self.send(Request::Mute(on));
    }

    pub fn deafen(&self, on: bool) {
        self.send(Request::Deafen(on));
    }

    pub fn sign_out(&self) {
        self.send(Request::SignOut);
    }
}

/// Discord's own starter, if it is on this PC.
pub fn installed() -> Option<PathBuf> {
    let update = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Discord\Update.exe");
    update.is_file().then_some(update)
}

/// Starts Discord, or brings it to the front when it is already running.
fn launch(minimized: bool) -> bool {
    let args = if minimized { "--processStart Discord.exe --process-start-args --start-minimized" } else { "--processStart Discord.exe" };
    installed().is_some_and(|update| shell::open(&update.to_string_lossy(), Some(args), minimized).is_ok())
}

#[derive(Debug)]
enum Error {
    /// Discord was closed, or never ran.
    Gone,
    Cancelled,
    TimedOut,
    Refused { code: i64, message: String },
}

impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::Gone
    }
}

/// One connection to Discord. Windows can't read and write a plain pipe at the same time, so this only
/// reads once there is something to read.
struct Pipe {
    file: File,
    calls: u64,
    events: VecDeque<Value>,
}

impl Pipe {
    fn open() -> Result<Self, Error> {
        let mut pipe = Self { file: open_pipe().ok_or(Error::Gone)?, calls: 0, events: VecDeque::new() };
        send(&mut pipe.file, 0, &json!({ "v": 1, "client_id": CLIENT_ID }))?;
        let deadline = Instant::now() + REPLY_TIMEOUT;
        while Instant::now() < deadline {
            match pipe.read()? {
                Some(message) if message["evt"] == "READY" => return Ok(pipe),
                Some(message) => return Err(refused(&message["data"])),
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        Err(Error::TimedOut)
    }

    fn read(&mut self) -> Result<Option<Value>, Error> {
        let mut waiting = 0;
        unsafe { PeekNamedPipe(HANDLE(self.file.as_raw_handle()), None, 0, None, Some(&mut waiting), None) }.map_err(|_| Error::Gone)?;
        if waiting == 0 {
            return Ok(None);
        }
        match receive_frame(&mut self.file)? {
            (2, _) => Err(Error::Gone),
            (3, ping) => {
                send(&mut self.file, 4, &ping)?;
                Ok(None)
            }
            (_, message) => Ok(Some(message)),
        }
    }

    fn call(&mut self, command: &str, args: Value) -> Result<Value, Error> {
        self.call_until(json!({ "cmd": command, "args": args }), REPLY_TIMEOUT, || false)
    }

    /// Events that arrive before the answer are kept for later.
    fn call_until(&mut self, mut request: Value, timeout: Duration, cancelled: impl Fn() -> bool) -> Result<Value, Error> {
        self.calls += 1;
        let nonce = self.calls.to_string();
        request["nonce"] = json!(nonce);
        send(&mut self.file, 1, &request)?;
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            match self.read()? {
                Some(mut message) if message["nonce"] == nonce.as_str() => {
                    return if message["evt"] == "ERROR" { Err(refused(&message["data"])) } else { Ok(message["data"].take()) };
                }
                Some(message) => self.events.push_back(message),
                None if cancelled() => return Err(Error::Cancelled),
                None => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        Err(Error::TimedOut)
    }

    fn subscribe(&mut self, on: bool, event: &str, args: Value) -> Result<(), Error> {
        let command = if on { "SUBSCRIBE" } else { "UNSUBSCRIBE" };
        self.call_until(json!({ "cmd": command, "evt": event, "args": args }), REPLY_TIMEOUT, || false).map(drop)
    }
}

fn refused(data: &Value) -> Error {
    Error::Refused { code: data["code"].as_i64().unwrap_or(0), message: text(&data["message"]) }
}

/// What has to happen in the call's own channel to keep its list right.
const CALL_EVENTS: [&str; 5] = ["VOICE_STATE_CREATE", "VOICE_STATE_UPDATE", "VOICE_STATE_DELETE", "SPEAKING_START", "SPEAKING_STOP"];

struct Worker {
    ui: UiHandle,
    requests: Receiver<Request>,
    pipe: Option<Pipe>,
    /// Signed in, so everything can be used.
    ready: bool,
    call: Option<Call>,
}

impl Worker {
    fn run(mut self) {
        let mut wait = Duration::ZERO;
        loop {
            // Without a connection or a permission there is nothing to do until someone asks.
            let request = if self.pipe.is_some() {
                self.requests.recv_timeout(POLL)
            } else if secrets::is_saved(SAVED) {
                self.requests.recv_timeout(std::mem::replace(&mut wait, RECONNECT))
            } else {
                self.requests.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            let result = match request {
                Ok(request) => self.handle(request),
                Err(RecvTimeoutError::Timeout) if self.pipe.is_none() => {
                    self.connect_quietly();
                    Ok(())
                }
                Err(RecvTimeoutError::Timeout) => Ok(()),
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if let Err(error) = result.and_then(|()| self.follow_events()) {
                self.failed(error);
            }
        }
    }

    fn show(&self, change: impl FnOnce(&mut Voice) + Send + 'static) {
        self.ui.post(move |app| change(&mut app.model.voice));
    }

    fn status(&self, status: Status) {
        self.show(move |voice| {
            voice.status = status;
            voice.error = None;
        });
    }

    fn failed(&mut self, error: Error) {
        let message = match error {
            Error::Cancelled => return,
            Error::Gone => {
                (self.pipe, self.ready, self.call) = (None, false, None);
                return self.show(|voice| *voice = Voice { status: Status::NotRunning, ..Default::default() });
            }
            Error::TimedOut => "Discord didn't answer. Try again.".to_owned(),
            Error::Refused { code, message } => {
                paths::append_log(LOG, &format!("voice: {code} {message}"));
                format!("Discord said no: {message}")
            }
        };
        self.show(move |voice| voice.error = Some(message));
    }

    fn pipe(&mut self) -> Result<&mut Pipe, Error> {
        self.pipe.as_mut().ok_or(Error::Gone)
    }

    fn handle(&mut self, request: Request) -> Result<(), Error> {
        // Picking things in a list that has gone stale is no reason to complain.
        if !self.ready && !matches!(request, Request::Open | Request::StartDiscord | Request::AskPermission | Request::SignOut) {
            return Ok(());
        }
        match request {
            Request::Open if self.ready => self.load(),
            Request::Open => self.connect(),
            Request::StartDiscord => self.start_discord(),
            Request::AskPermission => self.ask_permission(),
            Request::Cancel => Ok(()),
            Request::ShowServer(id) => self.show_server(id),
            Request::Join { channel, leave_other } => self.join(channel, leave_other),
            Request::Leave => {
                self.pipe()?.call("SELECT_VOICE_CHANNEL", json!({ "channel_id": null }))?;
                self.follow_call()
            }
            Request::Mute(on) => self.set_voice(json!({ "mute": on })),
            Request::Deafen(on) => self.set_voice(json!({ "deaf": on })),
            Request::SignOut => {
                secrets::forget(SAVED);
                (self.pipe, self.ready, self.call) = (None, false, None);
                self.show(|voice| *voice = Voice { status: Status::NeedsPermission, ..Default::default() });
                Ok(())
            }
        }
    }

    // --- Connecting ---

    fn start_discord(&mut self) -> Result<(), Error> {
        self.status(Status::Starting);
        if !launch(true) {
            self.status(Status::NotRunning);
            self.show(|voice| voice.error = Some("Couldn't start Discord.".into()));
            return Ok(());
        }
        let deadline = Instant::now() + START_TIMEOUT;
        loop {
            match Pipe::open() {
                Ok(pipe) => {
                    self.pipe = Some(pipe);
                    return self.connect();
                }
                // It answers a while before it is ready to be used.
                Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_secs(1)),
                Err(error) => return Err(error),
            }
        }
    }

    /// Nobody asked, so there is nobody to tell when it doesn't work.
    fn connect_quietly(&mut self) {
        if self.connect().is_err() {
            (self.pipe, self.ready, self.call) = (None, false, None);
            self.show(|voice| *voice = Voice { status: Status::NotRunning, ..Default::default() });
        }
    }

    fn connect(&mut self) -> Result<(), Error> {
        if self.pipe.is_none() {
            self.pipe = Some(Pipe::open()?);
        }
        let Some(mut account) = secrets::load::<Account>(SAVED) else {
            self.status(Status::NeedsPermission);
            return Ok(());
        };
        if account.expires <= unix_now() + 60 {
            let form = [("grant_type", "refresh_token"), ("refresh_token", account.refresh_token.as_str()), ("client_id", CLIENT_ID)];
            match request_token(&form) {
                Ok(renewed) => {
                    account = renewed;
                    secrets::save(SAVED, &account);
                }
                Err(Error::Refused { code, message }) if code < 500 => {
                    paths::append_log(LOG, &format!("voice: couldn't renew the permission: {message}"));
                    secrets::forget(SAVED);
                    self.status(Status::NeedsPermission);
                    return Ok(());
                }
                Err(error) => return Err(error),
            }
        }
        match self.pipe()?.call("AUTHENTICATE", json!({ "access_token": account.access_token })) {
            Ok(_) => self.signed_in(),
            // Taken back in Discord's settings.
            Err(Error::Refused { message, .. }) => {
                paths::append_log(LOG, &format!("voice: the permission no longer works: {message}"));
                secrets::forget(SAVED);
                self.status(Status::NeedsPermission);
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    /// Discord asks the user itself, in its own window.
    fn ask_permission(&mut self) -> Result<(), Error> {
        self.status(Status::Asking);
        let result = self.authorize();
        if result.is_err() {
            self.status(Status::NeedsPermission);
        }
        secrets::save(SAVED, &result?);
        self.ui.post(|app| app.show_launcher()); // back from Discord
        self.connect()
    }

    fn authorize(&mut self) -> Result<Account, Error> {
        // A question left open from before would block this one.
        self.pipe = Some(Pipe::open()?);
        launch(false);
        let verifier = random_text();
        let request = json!({ "cmd": "AUTHORIZE", "args": {
            "client_id": CLIENT_ID, "scopes": SCOPES, "code_challenge": challenge(&verifier), "code_challenge_method": "S256",
        } });
        let requests = &self.requests;
        let cancelled = || !matches!(requests.try_recv(), Ok(Request::Open) | Err(TryRecvError::Empty));
        let answer = self.pipe.as_mut().ok_or(Error::Gone)?.call_until(request, PERMISSION_TIMEOUT, cancelled);
        if answer.is_err() {
            self.pipe = None; // takes the question back
        }
        let code = text(&answer?["code"]);
        request_token(&[("grant_type", "authorization_code"), ("code", &code), ("client_id", CLIENT_ID), ("code_verifier", &verifier)])
    }

    fn signed_in(&mut self) -> Result<(), Error> {
        self.ready = true;
        let pipe = self.pipe()?;
        pipe.subscribe(true, "VOICE_CHANNEL_SELECT", json!({}))?;
        pipe.subscribe(true, "VOICE_SETTINGS_UPDATE", json!({}))?;
        self.load()
    }

    // --- Using it ---

    fn load(&mut self) -> Result<(), Error> {
        let pipe = self.pipe()?;
        let servers = servers(&pipe.call("GET_GUILDS", json!({}))?);
        let settings = pipe.call("GET_VOICE_SETTINGS", json!({}))?;
        self.show_settings(&settings);
        self.show(move |voice| {
            voice.status = Status::Ready;
            voice.servers = servers;
        });
        self.follow_call()
    }

    fn show_settings(&self, settings: &Value) {
        let (muted, deafened) = (settings["mute"] == true, settings["deaf"] == true);
        self.show(move |voice| (voice.muted, voice.deafened) = (muted, deafened));
    }

    fn show_server(&mut self, id: String) -> Result<(), Error> {
        let pipe = self.pipe()?;
        let all = pipe.call("GET_CHANNELS", json!({ "guild_id": id }))?;
        let mut channels = Vec::new();
        for channel in list(&all["channels"]).filter(|c| c["type"] == VOICE_CHANNEL) {
            match pipe.call("GET_CHANNEL", json!({ "channel_id": channel["id"] })) {
                Ok(details) => channels.extend(read_channel(&details)),
                Err(Error::Refused { .. }) => {} // hidden from this user
                Err(error) => return Err(error),
            }
        }
        channels.sort_by_key(|c| c.position);
        self.show(move |voice| {
            // They may have gone back meanwhile.
            if let Some((_, shown)) = voice.open.as_mut().filter(|(open, _)| *open == id) {
                *shown = Some(channels);
            }
        });
        Ok(())
    }

    fn join(&mut self, channel: Channel, leave_other: bool) -> Result<(), Error> {
        self.show(|voice| (voice.error, voice.switch_to) = (None, None));
        let mut args = json!({ "channel_id": channel.id });
        if leave_other {
            args["force"] = json!(true);
        }
        match self.pipe()?.call("SELECT_VOICE_CHANNEL", args) {
            Ok(_) => self.follow_call(),
            Err(Error::Refused { code: ALREADY_IN_CALL, .. }) if !leave_other => {
                self.show(|voice| voice.switch_to = Some(channel));
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    fn set_voice(&mut self, change: Value) -> Result<(), Error> {
        let settings = self.pipe()?.call("SET_VOICE_SETTINGS", change)?;
        self.show_settings(&settings);
        Ok(())
    }

    /// Finds out which call the user is in, and listens for changes in that one only.
    fn follow_call(&mut self) -> Result<(), Error> {
        let old = self.call.take();
        let pipe = self.pipe()?;
        let channel = read_channel(&pipe.call("GET_SELECTED_VOICE_CHANNEL", json!({}))?);
        let id = |c: &Channel| json!({ "channel_id": c.id });
        if old.as_ref().map(|call| &call.channel.id) != channel.as_ref().map(|c| &c.id) {
            for event in CALL_EVENTS {
                if let Some(old) = &old {
                    // Discord may have dropped it already.
                    match pipe.subscribe(false, event, id(&old.channel)) {
                        Err(Error::Refused { .. }) | Ok(()) => {}
                        Err(error) => return Err(error),
                    }
                }
                if let Some(new) = &channel {
                    pipe.subscribe(true, event, id(new))?;
                }
            }
        }
        let server = match channel.as_ref().and_then(|c| c.server.clone()) {
            Some(server) => pipe.call("GET_GUILD", json!({ "guild_id": server })).map(|g| text(&g["name"])).unwrap_or_default(),
            None => "Direct call".to_owned(),
        };
        self.call = channel.map(|channel| Call { channel, server });
        self.show_call();
        Ok(())
    }

    fn show_call(&self) {
        let call = self.call.clone();
        self.show(move |voice| voice.current = call);
    }

    fn follow_events(&mut self) -> Result<(), Error> {
        let Some(pipe) = &mut self.pipe else { return Ok(()) };
        while let Some(message) = pipe.read()? {
            pipe.events.push_back(message);
        }
        let mut moved = false;
        let mut changed = false;
        while let Some(event) = self.pipe()?.events.pop_front() {
            match event["evt"].as_str() {
                Some("VOICE_CHANNEL_SELECT") => moved = true,
                Some("VOICE_SETTINGS_UPDATE") => self.show_settings(&event["data"]),
                Some(name) => {
                    if let Some(call) = &mut self.call {
                        changed |= apply(&mut call.channel, name, &event["data"]);
                    }
                }
                None => {}
            }
        }
        if moved && self.ready {
            self.follow_call()?;
        } else if changed {
            self.show_call();
        }
        Ok(())
    }
}

/// Updates who is in the channel and who is talking. True if anything changed.
fn apply(channel: &mut Channel, event: &str, data: &Value) -> bool {
    match event {
        "VOICE_STATE_CREATE" | "VOICE_STATE_UPDATE" => {
            let Some(mut member) = read_member(data) else { return false };
            match channel.members.iter_mut().find(|m| m.id == member.id) {
                Some(known) => {
                    member.speaking = known.speaking;
                    let changed = *known != member;
                    *known = member;
                    changed
                }
                None => {
                    channel.members.push(member);
                    true
                }
            }
        }
        "VOICE_STATE_DELETE" => {
            let before = channel.members.len();
            channel.members.retain(|m| data["user"]["id"] != m.id.as_str());
            channel.members.len() != before
        }
        "SPEAKING_START" | "SPEAKING_STOP" => {
            let member = channel.members.iter_mut().find(|m| data["user_id"] == m.id.as_str());
            let speaking = event == "SPEAKING_START";
            member.is_some_and(|m| std::mem::replace(&mut m.speaking, speaking) != speaking)
        }
        _ => false,
    }
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn servers(answer: &Value) -> Vec<Server> {
    let read = |s: &Value| Some(Server { id: s["id"].as_str()?.to_owned(), name: text(&s["name"]), icon: s["icon_url"].as_str().map(str::to_owned) });
    list(&answer["guilds"]).filter_map(read).collect()
}

fn read_channel(value: &Value) -> Option<Channel> {
    Some(Channel {
        id: value["id"].as_str()?.to_owned(),
        server: value["guild_id"].as_str().map(str::to_owned),
        name: text(&value["name"]),
        members: list(&value["voice_states"]).filter_map(read_member).collect(),
        position: value["position"].as_i64().unwrap_or(0),
    })
}

fn read_member(value: &Value) -> Option<Member> {
    let (user, state) = (&value["user"], &value["voice_state"]);
    let id = user["id"].as_str()?.to_owned();
    let name = [&value["nick"], &user["global_name"], &user["username"]].into_iter().map(text).find(|n| !n.is_empty());
    let avatar = user["avatar"].as_str().map(|hash| format!("https://cdn.discordapp.com/avatars/{id}/{hash}.png?size=128"));
    Some(Member {
        id,
        name: name.unwrap_or_default(),
        avatar,
        muted: state["mute"] == true || state["self_mute"] == true || state["suppress"] == true,
        deafened: state["deaf"] == true || state["self_deaf"] == true,
        speaking: false,
    })
}

// --- The saved permission ---

#[derive(Serialize, Deserialize)]
struct Account {
    access_token: String,
    refresh_token: String,
    /// Seconds since 1970.
    expires: u64,
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn request_token(form: &[(&str, &str)]) -> Result<Account, Error> {
    let failed = |code: i64, message: String| Error::Refused { code, message };
    let mut response = HTTP.post(TOKEN_URL).send_form(form.iter().copied()).map_err(|e| failed(599, format!("no connection ({e})")))?;
    let status = response.status().as_u16() as i64;
    let answer: Value = response.body_mut().read_to_vec().ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if status != 200 {
        let reason = answer["error_description"].as_str().or(answer["error"].as_str()).unwrap_or("no reason given");
        return Err(failed(status, reason.to_owned()));
    }
    match (answer["access_token"].as_str(), answer["refresh_token"].as_str()) {
        (Some(access), Some(refresh)) => Ok(Account {
            access_token: access.to_owned(),
            refresh_token: refresh.to_owned(),
            expires: unix_now() + answer["expires_in"].as_u64().unwrap_or(0),
        }),
        _ => Err(failed(500, "the answer was incomplete".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(id: &str, nick: Option<&str>, muted: bool) -> Value {
        json!({ "nick": nick, "mute": false, "user": { "id": id, "username": format!("user{id}"), "avatar": "abc" },
            "voice_state": { "mute": false, "deaf": false, "self_mute": muted, "self_deaf": false, "suppress": false } })
    }

    #[test]
    fn reads_servers_and_channels() {
        let answer = json!({ "guilds": [{ "id": "1", "name": "Friends", "icon_url": "https://x/i.png" }, { "id": "2", "name": "Bare" }] });
        let servers = servers(&answer);
        assert_eq!((servers.len(), servers[0].icon.as_deref(), servers[1].icon.as_deref()), (2, Some("https://x/i.png"), None));

        let channel = read_channel(&json!({ "id": "7", "guild_id": "1", "name": "General", "type": 2, "position": 3,
            "voice_states": [person("5", Some("Nick"), true), person("6", None, false)] })).unwrap();
        assert_eq!((channel.position, channel.members.len()), (3, 2));
        assert_eq!((channel.members[0].name.as_str(), channel.members[0].muted), ("Nick", true));
        assert_eq!((channel.members[1].name.as_str(), channel.members[1].muted), ("user6", false));
        assert_eq!(channel.members[0].avatar.as_deref(), Some("https://cdn.discordapp.com/avatars/5/abc.png?size=128"));
        assert_eq!(read_channel(&Value::Null), None, "not in a call");
    }

    #[test]
    fn follows_who_is_there_and_talking() {
        let mut channel = Channel::default();
        assert!(apply(&mut channel, "VOICE_STATE_CREATE", &person("5", None, false)));
        assert!(apply(&mut channel, "SPEAKING_START", &json!({ "user_id": "5" })));
        assert!(!apply(&mut channel, "SPEAKING_START", &json!({ "user_id": "5" })));
        assert!(apply(&mut channel, "VOICE_STATE_UPDATE", &person("5", None, true)));
        assert!(channel.members[0].speaking && channel.members[0].muted, "muting doesn't touch the rest");
        assert!(!apply(&mut channel, "VOICE_STATE_UPDATE", &person("5", None, true)));
        assert!(!apply(&mut channel, "SPEAKING_START", &json!({ "user_id": "9" })));
        assert!(apply(&mut channel, "SPEAKING_STOP", &json!({ "user_id": "5" })));
        assert!(apply(&mut channel, "VOICE_STATE_DELETE", &person("5", None, false)));
        assert!(channel.members.is_empty());
    }
}
