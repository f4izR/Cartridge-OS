//! Downloads new versions and installs them when the launcher says so. The service runs with full rights,
//! so it finds out for itself what to install and only trusts our own releases.

use cartridge_core::updates::{self, UpdateState};
use cartridge_core::paths;
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const NOTE: &str = "update.json";
const FILE_SHARE_READ: u32 = 1;
/// No windows, no questions, and no restarting Windows.
const SILENT: [&str; 4] = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-"];

/// Kept beside the installer, so a downloaded update survives switching the PC off.
#[derive(Serialize, Deserialize)]
struct Note {
    version: String,
    sha256: String,
    /// Already tried. If this version still runs afterwards, it didn't work.
    attempted: bool,
}

#[derive(Clone)]
pub struct Updater {
    folder: PathBuf,
    state: Arc<Mutex<UpdateState>>,
}

/// Inside the app's own folder, which only administrators can write to.
pub fn default_folder() -> Option<PathBuf> {
    if paths::is_trial_run() {
        return Some(paths::data_dir().join("Updates"));
    }
    Some(std::env::current_exe().ok()?.parent()?.parent()?.join("Updates"))
}

/// Beside the updates, so it is easy to find and goes when the app is uninstalled.
pub fn log(message: &str) {
    if let Some(folder) = default_folder() {
        paths::append_to(&folder.with_file_name("service.log"), message);
    }
}

impl Updater {
    pub fn new(folder: PathBuf) -> Self {
        let state = Arc::new(Mutex::new(found(&folder)));
        Self { folder, state }
    }

    fn lock(&self) -> MutexGuard<'_, UpdateState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn state(&self) -> UpdateState {
        let state = self.lock();
        if *state == UpdateState::Idle {
            // The installer of the last update was still running when this service started.
            let _ = std::fs::remove_dir_all(&self.folder);
        }
        state.clone()
    }

    /// Starts downloading the newest version, unless that is going on already.
    pub fn download(&self) {
        let mut state = self.lock();
        if matches!(*state, UpdateState::Downloading { .. }) {
            return;
        }
        *state = UpdateState::Downloading { version: String::new(), done: 0, total: 0 };
        let updater = self.clone();
        std::thread::spawn(move || {
            let end = updater.run_download();
            if let UpdateState::Failed { version, message, .. } = &end {
                log(&format!("couldn't download version {version}: {message}"));
            }
            *updater.lock() = end;
        });
    }

    fn run_download(&self) -> UpdateState {
        let Some(info) = updates::check() else { return found(&self.folder) };
        let failed = |message: String| UpdateState::Failed { version: info.version.clone(), message, retry: true };
        let Some(((url, hash), path)) = info.installer().zip(installer_path(&self.folder, &info.version)) else {
            return failed("the release can't be installed automatically".into());
        };
        let _ = std::fs::remove_dir_all(&self.folder);
        let progress = |done, total| *self.lock() = UpdateState::Downloading { version: info.version.clone(), done, total };
        let result = std::fs::create_dir_all(&self.folder)
            .and_then(|()| updates::download(url, Some(hash), &path, progress))
            .and_then(|()| self.write(&Note { version: info.version.clone(), sha256: hash.to_owned(), attempted: false }));
        match result {
            Ok(()) => UpdateState::Ready { version: info.version.clone() },
            Err(error) => failed(error.to_string()),
        }
    }

    fn write(&self, note: &Note) -> std::io::Result<()> {
        std::fs::write(self.folder.join(NOTE), serde_json::to_vec(note)?)
    }

    /// Starts the installer, which stops this service and starts the new one. Returns its process id.
    pub fn install(&self) -> Result<u32, String> {
        let mut state = self.lock();
        if !matches!(*state, UpdateState::Ready { .. }) {
            return Err("no update is ready".into());
        }
        let result = self.run_installer();
        if let Err(message) = &result {
            log(&format!("couldn't install the update: {message}"));
        }
        // If all goes well the new version finds out it is done. Until then it counts as not having worked.
        *state = found(&self.folder);
        result
    }

    fn run_installer(&self) -> Result<u32, String> {
        let mut note = read(&self.folder).ok_or("the update is gone")?;
        let path = installer_path(&self.folder, &note.version).ok_or("bad version")?;
        note.attempted = true;
        self.write(&note).map_err(|e| e.to_string())?;
        // Nobody can change the file between checking and starting it while this is open.
        let file = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&path).map_err(|e| e.to_string())?;
        if !updates::hash_of(&file).map_err(|e| e.to_string())?.eq_ignore_ascii_case(&note.sha256) {
            return Err("the installer was changed after downloading".into());
        }
        log(&format!("installing version {}", note.version));
        Command::new(&path).args(SILENT).spawn().map(|child| child.id()).map_err(|e| e.to_string())
    }
}

fn installer_path(folder: &Path, version: &str) -> Option<PathBuf> {
    Some(folder.join(format!("CartridgeOS-Setup-{}.exe", updates::file_version(version)?)))
}

fn read(folder: &Path) -> Option<Note> {
    serde_json::from_slice(&std::fs::read(folder.join(NOTE)).ok()?).ok()
}

/// What an earlier run left behind. Cleans up once the update is in.
fn found(folder: &Path) -> UpdateState {
    let Some(note) = read(folder) else { return UpdateState::Idle };
    if !updates::is_newer(&note.version) {
        let _ = std::fs::remove_dir_all(folder);
        return UpdateState::Idle;
    }
    if note.attempted {
        return UpdateState::Failed { version: note.version, message: "it couldn't be installed".into(), retry: false };
    }
    match installer_path(folder, &note.version) {
        Some(path) if path.is_file() => UpdateState::Ready { version: note.version },
        _ => UpdateState::Idle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prepare(folder: &Path, version: &str, sha256: &str, attempted: bool) -> Updater {
        let note = Note { version: version.into(), sha256: sha256.into(), attempted };
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join(NOTE), serde_json::to_vec(&note).unwrap()).unwrap();
        std::fs::write(installer_path(folder, version).unwrap(), "abc").unwrap();
        Updater::new(folder.to_owned())
    }

    #[test]
    fn picks_up_where_it_left_off() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Updates");
        assert_eq!(Updater::new(folder.clone()).state(), UpdateState::Idle);
        assert_eq!(prepare(&folder, "99.0.0", "", false).state(), UpdateState::Ready { version: "99.0.0".into() });
        assert!(matches!(prepare(&folder, "99.0.0", "", true).state(), UpdateState::Failed { retry: false, .. }), "never tried twice by itself");
        assert_eq!(prepare(&folder, "0.1.0", "", true).state(), UpdateState::Idle);
        assert!(!folder.exists(), "tidied up once installed");

        // While the installer still runs its file can't be deleted, so that has to happen later.
        prepare(&folder, "0.1.0", "", true);
        let running = |f: &Path| OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(f).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("setup.exe"), "abc").unwrap();
        let file = running(&folder.join("setup.exe"));
        let updater = Updater::new(folder.clone());
        updater.state();
        assert!(folder.exists());
        drop(file);
        assert_eq!(updater.state(), UpdateState::Idle);
        assert!(!folder.exists());
    }

    #[test]
    fn refuses_a_changed_installer() {
        std::env::set_var(paths::DATA_DIR_ENV, std::env::temp_dir().join("CartridgeOS service test"));
        let dir = tempfile::tempdir().unwrap();
        let updater = prepare(dir.path(), "99.0.0", &"0".repeat(64), false);
        assert_eq!(updater.install(), Err("the installer was changed after downloading".into()));
        assert!(matches!(updater.state(), UpdateState::Failed { .. }));
        assert_eq!(updater.install(), Err("no update is ready".into()));
    }
}
