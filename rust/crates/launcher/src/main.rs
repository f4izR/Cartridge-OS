//! Cartridge OS: a fullscreen, controller-first game launcher for Windows.
#![windows_subsystem = "windows"]

mod app;
mod game;
mod input;
mod model;
mod platform;
mod services;
mod ui;
mod window;

use cartridge_core::ipc::{self, PipeRequest, PipeResponse, PipeServer};
use cartridge_core::paths;
use std::process::ExitCode;

const INSTANCE_MUTEX: &str = r"Global\CartridgeOS.SingleInstance";

fn main() -> ExitCode {
    log_panics();
    match std::env::args().nth(1).as_deref() {
        // For the installer and for diagnosing a PC: exit code 0 means it works.
        Some("--ipc-ping") => {
            let answer = ipc::send(ipc::DEFAULT_PIPE_NAME, &PipeRequest::new("GetGameCount"));
            return exit_code(answer.is_some_and(|a| a.success));
        }
        Some("--self-check-sound") => return exit_code(services::sound::clips_are_valid()),
        Some("--self-check-ipc") => return exit_code(ipc_works()),
        _ => {}
    }

    let Some(_instance) = platform::system::SingleInstance::acquire(INSTANCE_MUTEX) else {
        // Already running: have that one come to the front.
        ipc::send(app::LAUNCHER_PIPE, &PipeRequest::new("ShowLauncher"));
        return ExitCode::SUCCESS;
    };
    match app::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            paths::append_log("crash.log", &format!("Couldn't start: {error}"));
            let text = format!("Cartridge OS couldn't start.\n\n{error}");
            rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("Cartridge OS").set_description(text).show();
            ExitCode::FAILURE
        }
    }
}

fn exit_code(ok: bool) -> ExitCode {
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn ipc_works() -> bool {
    let pipe = format!("CartridgeOS.SelfCheck.{}", std::process::id());
    let _server = PipeServer::start(&pipe, |request: PipeRequest| PipeResponse::ok(request.command));
    ipc::send(&pipe, &PipeRequest::new("Ping")).is_some_and(|a| a.success && a.payload.as_deref() == Some("Ping"))
}

fn log_panics() {
    std::panic::set_hook(Box::new(|info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        paths::append_log("crash.log", &format!("{info}\n{backtrace}"));
    }));
}

/// Points every test at one throwaway data folder, so none of them touches the user's library.
#[cfg(test)]
pub fn test_data_dir() {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = tempfile::tempdir().expect("a temp dir");
        std::env::set_var(paths::DATA_DIR_ENV, dir.path());
        dir
    });
}
