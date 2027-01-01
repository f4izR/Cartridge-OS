//! Discord Rich Presence over its local named pipe. Does nothing when Discord isn't running.

use cartridge_core::paths::append_log;
use serde_json::{json, Value};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::sync::mpsc::{channel, Sender};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CLIENT_ID: &str = "1535179486117502976";
const LOG: &str = "discord.log";
/// The logo by its address, so that a new one shows up without uploading it in Discord's developer portal.
const LOGO: &str = "https://raw.githubusercontent.com/f4izR/Cartridge-OS/main/assets/logo/discord-asset-1024.png";
/// Replies are a few hundred bytes. Anything huge means we lost the framing.
const MAX_FRAME: usize = 1 << 20;

pub struct Discord(Sender<Option<String>>);

impl Discord {
    pub fn start() -> Self {
        let (tx, rx) = channel::<Option<String>>();
        let _ = std::thread::Builder::new().name("discord".into()).spawn(move || {
            let app_started = unix_now();
            let mut connection = connect();
            if let Some(pipe) = &mut connection {
                let _ = set_activity(pipe, None, app_started);
            }
            while let Ok(game) = rx.recv() {
                // Discord may have been started or restarted since.
                if connection.is_none() {
                    connection = connect();
                }
                let Some(pipe) = &mut connection else { continue };
                if let Err(error) = set_activity(pipe, game.as_deref(), app_started) {
                    append_log(LOG, &format!("SET_ACTIVITY failed: {error}"));
                    connection = None;
                }
            }
        });
        Self(tx)
    }

    /// `None` goes back to "Browsing the library".
    pub fn set_game(&self, title: Option<&str>) {
        let _ = self.0.send(title.map(str::to_owned));
    }
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// `None` while Discord isn't running.
pub fn open_pipe() -> Option<File> {
    let open = |name: String| OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\{name}")).ok();
    // For trying things out against a stand-in while the real Discord is running.
    #[cfg(debug_assertions)]
    if let Ok(stand_in) = std::env::var("CARTRIDGEOS_TEST_DISCORD") {
        return open(stand_in);
    }
    (0..10).find_map(|i| open(format!("discord-ipc-{i}")))
}

fn connect() -> Option<File> {
    let Some(mut pipe) = open_pipe() else {
        append_log(LOG, "no discord-ipc pipe found, Discord isn't running");
        return None;
    };
    let response = send(&mut pipe, 0, &json!({ "v": 1, "client_id": CLIENT_ID })).and_then(|()| receive(&mut pipe));
    match response {
        Ok(reply) if reply["evt"] != "ERROR" => {
            append_log(LOG, "connected");
            Some(pipe)
        }
        Ok(reply) => {
            append_log(LOG, &format!("handshake rejected: {}", reply["data"]["message"]));
            None
        }
        Err(error) => {
            append_log(LOG, &format!("handshake failed: {error}"));
            None
        }
    }
}

fn activity(game: Option<&str>, app_started: u64, now: u64) -> Value {
    let (details, state, start) = match game {
        Some(title) => (title, "Playing", now),
        None => ("Browsing the library", "In Cartridge OS", app_started),
    };
    json!({
        "details": details,
        "state": state,
        "timestamps": { "start": start },
        "assets": { "large_image": LOGO, "large_text": "Cartridge OS" },
    })
}

fn set_activity(pipe: &mut File, game: Option<&str>, app_started: u64) -> io::Result<()> {
    let now = unix_now();
    let request = json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": std::process::id(), "activity": activity(game, app_started, now) },
        "nonce": format!("{now}-{}", game.unwrap_or("idle")),
    });
    send(pipe, 1, &request)?;
    receive(pipe).map(drop)
}

pub fn send(pipe: &mut impl Write, opcode: i32, payload: &Value) -> io::Result<()> {
    let json = serde_json::to_vec(payload)?;
    let mut frame = Vec::with_capacity(8 + json.len());
    frame.extend(opcode.to_le_bytes());
    frame.extend((json.len() as i32).to_le_bytes());
    frame.extend(json);
    pipe.write_all(&frame)?;
    pipe.flush()
}

fn receive(pipe: &mut impl Read) -> io::Result<Value> {
    receive_frame(pipe).map(|(_, value)| value)
}

/// The opcode and its payload.
pub fn receive_frame(pipe: &mut impl Read) -> io::Result<(i32, Value)> {
    let mut header = [0u8; 8];
    pipe.read_exact(&mut header)?;
    let opcode = i32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if length > MAX_FRAME {
        return Err(io::Error::other("oversized frame"));
    }
    let mut body = vec![0u8; length];
    pipe.read_exact(&mut body)?;
    Ok((opcode, serde_json::from_slice(&body)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let mut wire = Vec::new();
        send(&mut wire, 1, &activity(Some("Hades"), 1, 2)).unwrap();
        assert_eq!(wire[..4], [1, 0, 0, 0]);
        let value = receive(&mut wire.as_slice()).unwrap();
        assert_eq!((value["details"].as_str(), value["timestamps"]["start"].as_u64()), (Some("Hades"), Some(2)));
        assert!(receive(&mut &[0u8, 0, 0, 0, 255, 255, 255, 255][..]).is_err());
    }
}
