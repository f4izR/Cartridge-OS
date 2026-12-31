//! Request/response over a Windows named pipe: a little-endian `i32` length, then UTF-8 JSON. One
//! request per connection. Wire-compatible with the .NET version.

mod client;
pub mod framing;
mod server;

pub use client::{send, send_with_timeout};
pub use server::PipeServer;

use serde::{Deserialize, Serialize};

const SERVICE_PIPE: &str = "CartridgeOS.IPC";

/// Where the background service listens. Trial runs have their own, away from the installed one.
pub fn service_pipe() -> &'static str {
    if crate::paths::is_trial_run() { "CartridgeOS.IPC.Trial" } else { SERVICE_PIPE }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PipeRequest {
    pub command: String,
    #[serde(default)]
    pub payload: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PipeResponse {
    pub success: bool,
    #[serde(default)]
    pub payload: Option<String>,
}

impl PipeRequest {
    pub fn new(command: impl Into<String>) -> Self {
        Self { command: command.into(), payload: None }
    }
}

impl PipeResponse {
    pub fn ok(payload: impl Into<String>) -> Self {
        Self { success: true, payload: Some(payload.into()) }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self { success: false, payload: Some(message.into()) }
    }
}

// Every real command is a short fixed word. Anything far outside that shape is refused before a handler
// sees it.
const MAX_COMMAND_CHARS: usize = 256;
const MAX_PAYLOAD_CHARS: usize = 4096;

/// Decodes, validates and dispatches one request.
pub fn dispatch(json: &str, handler: impl FnOnce(PipeRequest) -> PipeResponse) -> PipeResponse {
    let Ok(request) = serde_json::from_str::<PipeRequest>(json) else {
        return PipeResponse::error("malformed request");
    };
    if request.command.trim().is_empty() || request.command.encode_utf16().count() > MAX_COMMAND_CHARS {
        return PipeResponse::error("invalid command");
    }
    if request.payload.as_ref().is_some_and(|p| p.encode_utf16().count() > MAX_PAYLOAD_CHARS) {
        return PipeResponse::error("payload too large");
    }
    handler(request)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_rejects_bad_requests() {
        let run = |json: &str| dispatch(json, |r| PipeResponse::ok(r.command));
        assert_eq!(run(r#"{"Command":"Ping","Payload":null}"#), PipeResponse::ok("Ping"));
        assert_eq!(run(r#"{"Command":"Ping"}"#), PipeResponse::ok("Ping"));
        assert_eq!(run("nope"), PipeResponse::error("malformed request"));
        assert_eq!(run("null"), PipeResponse::error("malformed request"));
        assert_eq!(run(r#"{"Command":"  "}"#), PipeResponse::error("invalid command"));
        assert_eq!(run(&format!(r#"{{"Command":"{}"}}"#, "x".repeat(257))), PipeResponse::error("invalid command"));
        assert_eq!(
            run(&format!(r#"{{"Command":"a","Payload":"{}"}}"#, "x".repeat(4097))),
            PipeResponse::error("payload too large")
        );
    }

    #[test]
    fn round_trips_over_a_real_pipe() {
        let name = format!("CartridgeOS.Test.{}", std::process::id());
        let server = PipeServer::start(&name, |request| match request.command.as_str() {
            "Ping" => PipeResponse::ok("Pong"),
            other => PipeResponse::error(format!("unknown command '{other}'")),
        });
        for _ in 0..5 {
            assert_eq!(send(&name, &PipeRequest::new("Ping")), Some(PipeResponse::ok("Pong")));
        }
        assert!(!send(&name, &PipeRequest::new("Nope")).unwrap().success);
        drop(server);
        assert_eq!(send_with_timeout(&name, &PipeRequest::new("Ping"), std::time::Duration::from_millis(200)), None);
    }
}
