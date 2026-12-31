//! Keeps the launcher up to date. The background service does the work; without it (or for a release it
//! can't install by itself) the user gets the installer to click through.

use crate::app::UiHandle;
use crate::platform::shell;
use cartridge_core::ipc::{self, PipeRequest};
use cartridge_core::updates::{self, UpdateInfo, UpdateState};
use std::io::Error;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

/// Shows the "Updating" screen from a copy of this program, as the original is being replaced meanwhile.
pub const FINISH_UPDATE: &str = "--finish-update";
/// Started by that copy, so it doesn't try the same update again.
pub const AFTER_UPDATE: &str = "--after-update";

const CHECK_INTERVAL: Duration = Duration::from_secs(4 * 60 * 60);
const POLL: Duration = Duration::from_millis(300);

fn ask(command: &str, timeout: Duration) -> Option<String> {
    ipc::send_with_timeout(ipc::service_pipe(), &PipeRequest::new(command), timeout).filter(|a| a.success)?.payload
}

/// `None` without a service that knows about updates.
fn state(command: &str, timeout: Duration) -> Option<UpdateState> {
    serde_json::from_str(&ask(command, timeout)?).ok()
}

/// Looks for updates now and then for as long as the launcher runs.
pub fn watch(ui: UiHandle) {
    std::thread::spawn(move || {
        let _ = std::fs::remove_file(helper()); // left from the last update
        loop {
            // The service may still be starting along with Windows.
            let before = state(updates::STATUS, Duration::from_secs(10));
            if let Some(info) = updates::check() {
                match before.filter(|_| info.installer().is_some()) {
                    Some(before) if wants_download(&before, &info.version) => download_now(&ui),
                    Some(_) => follow(&ui),
                    None => ui.post(move |app| app.model.update = Some(info)),
                }
            } else if before.is_some() {
                follow(&ui);
            }
            std::thread::sleep(CHECK_INTERVAL);
        }
    });
}

fn wants_download(state: &UpdateState, newest: &str) -> bool {
    match state {
        UpdateState::Idle => true,
        UpdateState::Downloading { .. } => false,
        UpdateState::Ready { version } => version != newest,
        UpdateState::Failed { version, retry, .. } => *retry || version != newest,
    }
}

/// For the "Try again" button.
pub fn download(ui: UiHandle) {
    std::thread::spawn(move || download_now(&ui));
}

fn download_now(ui: &UiHandle) {
    ask(updates::DOWNLOAD, Duration::from_secs(5));
    follow(ui);
}

/// Shows how the download is going until it ends one way or the other.
fn follow(ui: &UiHandle) {
    let mut shown = None;
    loop {
        let now = state(updates::STATUS, Duration::from_secs(5)).unwrap_or_default();
        if shown.as_ref() != Some(&now) {
            shown = Some(now.clone());
            let now = now.clone();
            ui.post(move |app| {
                // Asked once. After "later" the button is reminder enough.
                app.model.update_prompt |= now != app.model.update_state && matches!(now, UpdateState::Ready { .. });
                app.model.update_state = now;
            });
        }
        if !matches!(now, UpdateState::Downloading { .. }) {
            return;
        }
        std::thread::sleep(POLL);
    }
}

/// An update was downloaded earlier and is waiting for a restart.
pub fn is_waiting() -> bool {
    matches!(state(updates::STATUS, Duration::from_millis(400)), Some(UpdateState::Ready { .. }))
}

fn helper() -> PathBuf {
    // Not the launcher's own name: the installer closes everything called that.
    std::env::temp_dir().join("CartridgeOS.Updater.exe")
}

/// Hands over to the "Updating" screen. The launcher has to close right after.
pub fn restart_to_install() -> std::io::Result<()> {
    let launcher = std::env::current_exe()?;
    std::fs::copy(&launcher, helper())?;
    Command::new(helper()).arg(FINISH_UPDATE).arg(launcher).arg(std::process::id().to_string()).spawn()?;
    Ok(())
}

/// Starts the installer. Returns its process id.
pub fn install() -> Option<u32> {
    ask(updates::INSTALL, Duration::from_secs(20))?.parse().ok()
}

/// The way without the service: downloads the installer and opens it.
pub fn download_and_run(info: &UpdateInfo) -> std::io::Result<()> {
    let url = info.download_url.as_deref().filter(|u| u.starts_with("https://")).ok_or(Error::other("no download URL"))?;
    let version = updates::file_version(&info.version).ok_or(Error::other("bad version"))?;
    let path = std::env::temp_dir().join(format!("CartridgeOS-Setup-{version}.exe"));
    updates::download(url, info.sha256.as_deref(), &path, |_, _| {})?;
    shell::open(&path.to_string_lossy(), None, false).map_err(Error::other)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_only_when_needed() {
        let failed = |version: &str, retry| UpdateState::Failed { version: version.into(), message: String::new(), retry };
        assert!(wants_download(&UpdateState::Idle, "2.0.0"));
        assert!(!wants_download(&UpdateState::Downloading { version: "2.0.0".into(), done: 1, total: 2 }, "2.0.0"));
        assert!(!wants_download(&UpdateState::Ready { version: "2.0.0".into() }, "2.0.0"));
        assert!(wants_download(&UpdateState::Ready { version: "1.9.0".into() }, "2.0.0"));
        assert!(wants_download(&failed("2.0.0", true), "2.0.0"));
        assert!(!wants_download(&failed("2.0.0", false), "2.0.0"), "it wouldn't install, so don't keep trying");
        assert!(wants_download(&failed("2.0.0", false), "2.0.1"));
    }
}
