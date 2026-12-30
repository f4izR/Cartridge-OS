//! The background service. Started by Windows it runs as the "CartridgeOS" service; started by hand it
//! runs in the console until Ctrl+C. Restarting it after a crash is set up by the installer.

use cartridge_core::ipc::{PipeRequest, PipeResponse, PipeServer, DEFAULT_PIPE_NAME};
use cartridge_core::{paths, GameDatabase};
use std::ffi::OsString;
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::{define_windows_service, service_dispatcher};

const SERVICE_NAME: &str = "CartridgeOS";
const LOG: &str = "service.log";
/// What Windows answers when the program wasn't started as a service.
const ERROR_FAILED_SERVICE_CONTROLLER_CONNECT: i32 = 1063;

define_windows_service!(ffi_service_main, service_main);

fn main() -> ExitCode {
    match service_dispatcher::start(SERVICE_NAME, ffi_service_main) {
        Ok(()) => ExitCode::SUCCESS,
        Err(windows_service::Error::Winapi(error))
            if error.raw_os_error() == Some(ERROR_FAILED_SERVICE_CONTROLLER_CONNECT) =>
        {
            run_in_console()
        }
        Err(error) => {
            paths::append_log(LOG, &format!("couldn't start as a service: {error}"));
            ExitCode::FAILURE
        }
    }
}

fn run_in_console() -> ExitCode {
    match listen(DEFAULT_PIPE_NAME) {
        Ok(_server) => {
            println!("IPC server listening on pipe '{DEFAULT_PIPE_NAME}'. Press Ctrl+C to stop.");
            loop {
                std::thread::park();
            }
        }
        Err(error) => {
            eprintln!("Couldn't open the game library: {error}");
            ExitCode::FAILURE
        }
    }
}

fn service_main(_arguments: Vec<OsString>) {
    if let Err(error) = run_as_service() {
        paths::append_log(LOG, &format!("service failed: {error}"));
    }
}

fn run_as_service() -> windows_service::Result<()> {
    let (stop, stopped) = mpsc::channel();
    let handle = service_control_handler::register(SERVICE_NAME, move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            let _ = stop.send(());
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    })?;

    let server = match listen(DEFAULT_PIPE_NAME) {
        Ok(server) => server,
        Err(error) => {
            paths::append_log(LOG, &format!("couldn't open the game library: {error}"));
            return handle.set_service_status(status(ServiceState::Stopped, ServiceExitCode::ServiceSpecific(1)));
        }
    };
    handle.set_service_status(status(ServiceState::Running, ServiceExitCode::NO_ERROR))?;
    let _ = stopped.recv();
    handle.set_service_status(status(ServiceState::StopPending, ServiceExitCode::NO_ERROR))?;
    drop(server);
    handle.set_service_status(status(ServiceState::Stopped, ServiceExitCode::NO_ERROR))
}

fn status(state: ServiceState, exit_code: ServiceExitCode) -> ServiceStatus {
    let accepts = ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN;
    ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted: if state == ServiceState::Running { accepts } else { ServiceControlAccept::empty() },
        exit_code,
        checkpoint: 0,
        wait_hint: if state == ServiceState::StopPending { Duration::from_secs(5) } else { Duration::ZERO },
        process_id: None,
    }
}

/// Answers requests until the returned server is dropped.
fn listen(pipe_name: &str) -> Result<PipeServer, String> {
    std::fs::create_dir_all(paths::data_dir()).map_err(|e| e.to_string())?;
    let library = GameDatabase::open(paths::database()).map_err(|e| e.to_string())?;
    Ok(PipeServer::start(pipe_name, move |request| answer(&request, &library)))
}

fn answer(request: &PipeRequest, library: &GameDatabase) -> PipeResponse {
    match request.command.as_str() {
        "Ping" => PipeResponse::ok("Pong"),
        "GetGameCount" => match library.game_count() {
            Ok(count) => PipeResponse::ok(count.to_string()),
            Err(error) => PipeResponse::error(format!("couldn't read the library: {error}")),
        },
        other => PipeResponse::error(format!("unknown command '{other}'")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cartridge_core::Game;

    #[test]
    fn answers_the_known_commands_and_refuses_the_rest() {
        let folder = tempfile::tempdir().unwrap();
        let library = GameDatabase::open(folder.path().join("games.db")).unwrap();
        library.add_game(&Game::new("A", r"C:\a.exe")).unwrap();
        library.add_game(&Game::new("B", r"C:\b.exe")).unwrap();
        let ask = |command: &str| answer(&PipeRequest::new(command), &library);
        assert_eq!(ask("Ping"), PipeResponse::ok("Pong"));
        assert_eq!(ask("GetGameCount"), PipeResponse::ok("2"));
        assert_eq!(ask("Format"), PipeResponse::error("unknown command 'Format'"));
    }
}
