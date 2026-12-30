use super::names;
use std::path::{Path, PathBuf};

/// Plausible game executables directly inside a folder, biggest first. Unreadable folders are empty.
pub fn likely_game_executables(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(u64, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !name.to_ascii_lowercase().ends_with(".exe") || names::is_ignored_exe(&name) {
                return None;
            }
            let meta = entry.metadata().ok()?;
            meta.is_file().then(|| (meta.len(), entry.path()))
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().map(|(_, path)| path).collect()
}

pub fn likely_game_executable(dir: &Path) -> Option<PathBuf> {
    likely_game_executables(dir).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_biggest_real_exe() {
        let dir = tempfile::tempdir().unwrap();
        for (name, size) in [("unins000.exe", 9000), ("CrashHandler.exe", 200), ("MyGame.EXE", 5000), ("data.bin", 99999)] {
            std::fs::write(dir.path().join(name), vec![0u8; size]).unwrap();
        }
        assert_eq!(likely_game_executable(dir.path()).unwrap().file_name().unwrap(), "MyGame.EXE");
        assert!(likely_game_executable(&dir.path().join("missing")).is_none());
        std::fs::create_dir(dir.path().join("empty")).unwrap();
        assert!(likely_game_executable(&dir.path().join("empty")).is_none());
    }
}
