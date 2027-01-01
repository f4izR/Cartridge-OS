//! Where Cartridge OS keeps its files. Same locations as the original .NET app, so an existing library
//! carries straight over.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Points the whole app at a different data folder. Meant for tests and trying things out without
/// touching the real library.
pub const DATA_DIR_ENV: &str = "CARTRIDGEOS_DATA_DIR";

/// Whether this is a trial run with its own data folder.
pub fn is_trial_run() -> bool {
    std::env::var_os(DATA_DIR_ENV).is_some_and(|d| !d.is_empty())
}

/// `%LOCALAPPDATA%\CartridgeOS`
pub fn data_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(dir) = std::env::var_os(DATA_DIR_ENV).filter(|d| !d.is_empty()) {
            return PathBuf::from(dir);
        }
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("CartridgeOS")
    })
}

pub fn database() -> PathBuf {
    data_dir().join("games.db")
}

pub fn settings() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn artwork_cache() -> PathBuf {
    data_dir().join("ArtworkCache")
}

pub fn program_data() -> PathBuf {
    std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"))
}

/// `C:\` on almost every PC.
pub fn system_drive() -> String {
    let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    format!("{}\\", drive.trim_end_matches('\\'))
}

/// Appends one timestamped line to a log in the data folder. Logging must never break anything, so errors are dropped.
pub fn append_log(file_name: &str, message: &str) {
    let _ = std::fs::create_dir_all(data_dir());
    append_to(&data_dir().join(file_name), message);
}

/// The same for a log somewhere else.
pub fn append_to(path: &Path, message: &str) {
    use std::io::Write;
    /// Then it starts over, so logs stay small however long the app is used.
    const MAX_LOG: u64 = 512 * 1024;
    if path.metadata().is_ok_and(|m| m.len() > MAX_LOG) {
        let _ = std::fs::rename(path, path.with_extension("old.log"));
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{} {message}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}
