//! Best-effort search for DRM-free games: any folder with a plausible exe in it. Has no reliable "this is a
//! game" signal, so results always go through the user first.

use super::executables::likely_game_executables;
use super::names;
use crate::models::Game;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Win32::Storage::FileSystem::GetDriveTypeW;

/// Launchers' own install folders. The exe inside isn't a game, but games can be nested below.
const LAUNCHER_HUBS: &[&str] = &["GOG Galaxy", "Battle.net", "Origin", "EA Games", "Ubisoft Game Launcher"];

/// Nothing worth surfacing lives in these, at any depth.
const SKIPPED: &[&str] = &[
    "Common Files", "WindowsApps", "Internet Explorer", "Windows", "Windows NT", "Windows Defender",
    "Windows Defender Advanced Threat Protection", "Windows Kits", "Windows Mail", "Windows Media Player",
    "Windows Multimedia Platform", "Windows Photo Viewer", "Windows Portable Devices", "Windows Security",
    "Microsoft", "Microsoft Office", "Microsoft Office 15", "Microsoft Visual Studio", "Microsoft.NET",
    "Microsoft SDKs", "Microsoft Update Health Tools", "Microsoft OneDrive", "ModifiableWindowsApps",
    "NVIDIA Corporation", "Intel", "Realtek", "Reference Assemblies", "MSBuild", "dotnet",
    "InstallShield Installation Information", "Uninstall Information", "Google", "Application Verifier",
    "WindowsPowerShell", "Crashpad", "PCHealthCheck", "EasyAntiCheat_EOS", "EasyAntiCheat", "BattlEye",
    "Riot Vanguard", "RUXIM", "Attack Shark Software", "Git", "nodejs", "WinRAR", "WizTree", "qBittorrent",
    "Electronic Arts", "EA Desktop", "EA", "DroidCam", "Steam", "Epic Games", "Riot Games",
    "$Recycle.Bin", "System Volume Information", "ProgramData", "Recovery", "PerfLogs", "Config.Msi",
    "MSOCache", "node_modules", ".git", ".vs", "obj",
];

const MAX_DEPTH: usize = 8;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const DRIVE_FIXED: u32 = 3;

/// Program Files plus the usual spots on every other fixed drive, searched in depth.
pub fn scan_default_locations() -> Vec<Game> {
    scan_recursive(&default_roots())
}

fn default_roots() -> Vec<PathBuf> {
    let mut roots = program_files_dirs();
    let system = crate::paths::system_drive();
    for drive in fixed_drives() {
        if !drive.eq_ignore_ascii_case(&system) {
            roots.push(Path::new(&drive).join("Program Files"));
            roots.push(Path::new(&drive).join("Games"));
        }
    }
    roots
}

/// `Program Files` and `Program Files (x86)`, where they exist.
pub fn program_files_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for variable in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(dir) = std::env::var_os(variable).map(PathBuf::from).filter(|d| d.is_dir()) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }
    dirs
}

/// Root paths (`D:\`) of fixed drives that are ready.
pub fn fixed_drives() -> Vec<String> {
    ('A'..='Z')
        .map(|letter| format!("{letter}:\\"))
        .filter(|root| unsafe { GetDriveTypeW(&HSTRING::from(root.as_str())) } == DRIVE_FIXED)
        .filter(|root| std::fs::read_dir(root).is_ok())
        .collect()
}

/// Looks at each root and its immediate subfolders only.
pub fn scan_shallow(roots: &[PathBuf]) -> Vec<Game> {
    let mut games = Vec::new();
    for root in roots {
        let Ok(children) = std::fs::read_dir(root) else { continue };
        let root_name = folder_name(root);
        if !is_hub(&root_name) && !is_skipped(&root_name) {
            games.extend(candidates_in(root, &root_name));
        }
        let mut folders: Vec<PathBuf> = children.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        folders.sort();
        for folder in folders {
            let name = folder_name(&folder);
            if !is_hub(&name) && !is_skipped(&name) {
                games.extend(candidates_in(&folder, &name));
            }
        }
    }
    games
}

/// Walks whole trees, stopping at the first folder on each branch that holds an exe.
pub fn scan_recursive(roots: &[PathBuf]) -> Vec<Game> {
    let mut games = Vec::new();
    for root in roots {
        walk(root, None, 0, &mut games);
    }
    games
}

fn walk(dir: &Path, inherited_name: Option<&str>, depth: usize, games: &mut Vec<Game>) {
    let name = folder_name(dir);
    if is_skipped(&name) {
        return;
    }
    // Junctions and symlinks can loop.
    match std::fs::symlink_metadata(dir) {
        Ok(meta) if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 => {}
        _ => return,
    }

    let hub = is_hub(&name);
    let wrapper = names::is_wrapper_folder(&name) || inherited_name.is_some_and(|n| names::is_name_repeat(&name, n));
    // A drive root has no folder name of its own to offer.
    let own_name = (!name.is_empty()).then_some(name.as_str());
    let candidate = if hub { None } else if wrapper { inherited_name } else { own_name };

    if let Some(title) = candidate {
        let found = candidates_in(dir, title);
        if !found.is_empty() {
            games.extend(found); // claimed: don't also list something nested in this game's own folder
            return;
        }
    }
    if depth >= MAX_DEPTH {
        return;
    }
    let Ok(children) = std::fs::read_dir(dir) else { return };
    let mut folders: Vec<PathBuf> =
        children.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect();
    folders.sort();
    for child in folders {
        walk(&child, candidate, depth + 1, games);
    }
}

/// One exe is named after its folder. Several loose ones are each named after themselves.
fn candidates_in(folder: &Path, folder_name: &str) -> Vec<Game> {
    let exes = likely_game_executables(folder);
    if let [only] = exes.as_slice() {
        return vec![Game::new(folder_name, only.to_string_lossy())];
    }
    exes.iter()
        .map(|exe| {
            let stem = exe.file_stem().unwrap_or_default().to_string_lossy().replace('_', " ");
            Game::new(stem, exe.to_string_lossy())
        })
        .collect()
}

fn folder_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn is_hub(name: &str) -> bool {
    names::contains_ignore_case(LAUNCHER_HUBS, name)
}

fn is_skipped(name: &str) -> bool {
    names::contains_ignore_case(SKIPPED, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(root: &Path, folder: &str, exe: &str, size: usize) {
        let dir = root.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(exe), vec![0u8; size]).unwrap();
    }

    #[test]
    fn shallow_scan_finds_only_the_real_game() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path().join("Steam"); // the container itself may be on the skip list
        install(&root, "My Cool Game", "MyCoolGame.exe", 400);
        install(&root, "Steam", "steam.exe", 50);
        install(&root, "Common Files", "somelib.exe", 10);
        std::fs::create_dir(root.join("Empty Vendor Folder")).unwrap();
        let games = scan_shallow(&[root]);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].title, "My Cool Game");
        assert!(games[0].executable_path.ends_with("MyCoolGame.exe"));
    }

    #[test]
    fn a_picked_folder_can_be_the_game_itself() {
        let root = tempfile::tempdir().unwrap();
        install(root.path(), "Bogus EXE", "BogusGame.exe", 10);
        let games = scan_shallow(&[root.path().join("Bogus EXE")]);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].title, "Bogus EXE");
    }

    #[test]
    fn several_loose_exes_are_named_after_themselves() {
        let root = tempfile::tempdir().unwrap();
        for (exe, size) in [("First_Game.exe", 300), ("Second Game.exe", 200), ("unins000.exe", 10)] {
            install(root.path(), "Loose Exes", exe, size);
        }
        let games = scan_shallow(&[root.path().join("Loose Exes")]);
        assert_eq!(games.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(), ["First Game", "Second Game"]);
    }

    #[test]
    fn recursive_scan_names_games_after_their_real_folder() {
        let root = tempfile::tempdir().unwrap();
        install(root.path(), r"Vendor\Deep Game\live\win64", "shipping.exe", 10);
        install(root.path(), r"Vendor\Deep Game\live\win64\nested", "tool.exe", 10);
        install(root.path(), r"Battle.net\Hub Game", "hub.exe", 10);
        std::fs::write(root.path().join("Battle.net").join("Battle.net.exe"), [0u8]).unwrap();
        install(root.path(), r"node_modules\thing", "thing.exe", 10);
        let mut titles: Vec<_> = scan_recursive(&[root.path().to_owned()]).into_iter().map(|g| g.title).collect();
        titles.sort();
        assert_eq!(titles, ["Deep Game", "Hub Game"]);
    }
}
