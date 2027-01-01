//! What can be deleted to make room, because it is only there to save time: downloaded and resized
//! pictures, information about games, and logs. Never the library, the settings or pictures the user picked.

use cartridge_core::{artwork, paths};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

fn files(folder: &Path) -> impl Iterator<Item = PathBuf> {
    // Not into folders or links: nothing else is ours to delete.
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.filter(|e| e.file_type().is_ok_and(|t| t.is_file())).map(|e| e.path())
}

fn same(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// `in_use` are the pictures the library points to. Downloaded ones go anyway, as they can be had again.
fn removable(in_use: &[String]) -> Vec<PathBuf> {
    let in_use: HashSet<String> = in_use.iter().map(|p| same(p.as_ref())).collect();
    let pictures = paths::artwork_cache();
    let own = files(&pictures).chain(files(&super::artwork_cache::custom_dir())).filter(|p| !in_use.contains(&same(p)));
    let logs = files(paths::data_dir()).filter(|p| p.extension().is_some_and(|e| e == "log"));
    own.chain(files(&artwork::cache_dir())).chain(files(&cartridge_core::game_info::folder())).chain(logs).collect()
}

fn total(files: &[PathBuf]) -> u64 {
    files.iter().filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum()
}

pub fn size(in_use: &[String]) -> u64 {
    total(&removable(in_use))
}

/// How much that freed.
pub fn clear(in_use: &[String]) -> u64 {
    let gone = |file: &PathBuf| {
        let size = file.metadata().map_or(0, |m| m.len());
        std::fs::remove_file(file).map_or(0, |()| size)
    };
    removable(in_use).iter().map(gone).sum()
}

pub fn label(bytes: u64) -> String {
    format!("{:.0} MB", (bytes as f64 / 1_048_576.0).ceil())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_cant_be_had_again() {
        crate::test_data_dir();
        let data = paths::data_dir();
        let write = |path: PathBuf| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "12345").unwrap();
            path
        };
        let custom = crate::services::artwork_cache::custom_dir();
        let kept = [write(data.join("settings.cleanup.json")), write(custom.join("picked.png")), write(data.join("Other").join("a.log"))];
        let downloaded = write(artwork::cache_dir().join("Game_1.jpg"));
        let gone = [downloaded.clone(), write(custom.join("replaced.png")), write(data.join("cleanup.old.log")), write(cartridge_core::game_info::folder().join("987.json"))];
        let in_use = [kept[1].to_string_lossy().to_uppercase(), downloaded.to_string_lossy().into_owned()];
        assert!(size(&in_use) >= 20);
        assert!(clear(&in_use) >= 20);
        assert!(kept.iter().all(|f| f.exists()), "{kept:?}");
        assert!(gone.iter().all(|f| !f.exists()), "{gone:?}");
        assert_eq!((label(0).as_str(), label(1).as_str(), label(26_000_000).as_str()), ("0 MB", "1 MB", "25 MB"));
    }
}
