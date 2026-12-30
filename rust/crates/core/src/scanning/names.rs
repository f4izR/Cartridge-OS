//! Deciding what a game is called from the folders it lives in.

/// Folder names that describe a build rather than a game: `VALORANT\live\VALORANT.exe`.
const WRAPPER_FOLDER_NAMES: &[&str] = &[
    "live", "game", "pbe", "beta", "bin", "binaries", "build", "win64", "win32", "x64", "x86", "retail", "shipping",
    "release",
];

/// Installers, redistributables and crash reporters that sit beside a game's own exe.
const IGNORED_EXE_PREFIXES: &[&str] =
    &["unins", "setup", "install", "crashpad", "vc_redist", "redist", "dxsetup", "helper", "crashreporter"];

pub fn is_wrapper_folder(name: &str) -> bool {
    contains_ignore_case(WRAPPER_FOLDER_NAMES, name)
}

pub fn is_ignored_exe(file_name: &str) -> bool {
    let lower = file_name.to_lowercase();
    IGNORED_EXE_PREFIXES.iter().any(|p| lower.starts_with(p))
}

/// `Hollow Knight\hollow_knight` is the same name twice.
pub fn is_name_repeat(folder: &str, ancestor: &str) -> bool {
    let strip = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    strip(folder) == strip(ancestor)
}

/// The deepest folder in a path that actually names something.
pub fn title_from_path(path: &str) -> String {
    let segments: Vec<&str> = path.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    for i in (0..segments.len()).rev() {
        let segment = segments[i];
        if is_wrapper_folder(segment) || (i > 0 && is_name_repeat(segment, segments[i - 1])) {
            continue;
        }
        return segment.to_owned();
    }
    segments.last().copied().unwrap_or(path).to_owned()
}

pub(crate) fn contains_ignore_case(list: &[&str], name: &str) -> bool {
    list.iter().any(|n| n.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_skip_wrappers_and_repeats() {
        assert_eq!(title_from_path("C:/Riot Games/VALORANT/live/"), "VALORANT");
        assert_eq!(title_from_path("C:/Riot Games/League of Legends/Game/"), "League of Legends");
        assert_eq!(title_from_path(r"D:\Hollow Knight\hollow_knight\x64"), "Hollow Knight");
        assert_eq!(title_from_path(r"bin"), "bin");
        assert_eq!(title_from_path(""), "");
    }

    #[test]
    fn ignores_installer_leftovers() {
        assert!(is_ignored_exe("UNINS000.exe"));
        assert!(is_ignored_exe("vc_redist.x64.exe"));
        assert!(!is_ignored_exe("MyGame.exe"));
    }
}
