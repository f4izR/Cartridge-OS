use super::{framing, PipeRequest, PipeResponse};
use std::fs::OpenOptions;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const DEFAULT_TIMEOUT: Duration = Duration::from_millis(2000);

/// Sends one request. Any failure (nobody listening, timeout, garbage back) is `None`.
pub fn send(pipe_name: &str, request: &PipeRequest) -> Option<PipeResponse> {
    send_with_timeout(pipe_name, request, DEFAULT_TIMEOUT)
}

pub fn send_with_timeout(pipe_name: &str, request: &PipeRequest, timeout: Duration) -> Option<PipeResponse> {
    let path = format!(r"\\.\pipe\{pipe_name}");
    let json = serde_json::to_string(request).ok()?;
    let (tx, rx) = mpsc::channel();
    // Pipe reads can't be given a timeout, so the exchange runs on its own thread and is abandoned if slow.
    std::thread::spawn(move || {
        let _ = tx.send(exchange(&path, &json, timeout));
    });
    rx.recv_timeout(timeout).ok().flatten()
}

fn exchange(path: &str, json: &str, timeout: Duration) -> Option<PipeResponse> {
    let deadline = Instant::now() + timeout;
    let mut pipe = loop {
        // Busy and not-found are both transient: the server recreates its one instance between clients.
        match OpenOptions::new().read(true).write(true).open(path) {
            Ok(pipe) => break pipe,
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(15)),
            Err(_) => return None,
        }
    };
    framing::write_message(&mut pipe, json).ok()?;
    serde_json::from_str(&framing::read_message(&mut pipe)?).ok()
}
