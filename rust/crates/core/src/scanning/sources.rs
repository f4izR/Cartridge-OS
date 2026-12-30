use super::executables::likely_game_executable;
use super::{parsers, standalone};
use crate::models::{Game, STEAM_URI_PREFIX};
use crate::winutil::{registry_string, registry_subkeys, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use std::collections::HashSet;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const STEAM_KEY: &str = r"Software\Valve\Steam";

/// "Steamworks Common Redistributables", present in nearly every library and never a game.
const STEAM_REDISTRIBUTABLES: &str = "228980";

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub type ScanResult = io::Result<Vec<Game>>;

/// Launchers whose own records say what is installed. Safe to import without asking.
pub const TRUSTED_SOURCES: &[(&str, fn() -> ScanResult)] = &[
    ("Steam", scan_steam),
    ("Epic", scan_epic),
    ("Riot", scan_riot),
    ("GOG", || Ok(scan_publisher("GOG"))),
    ("Ubisoft", || Ok(scan_publisher("Ubisoft"))),
    ("EA", || Ok(scan_publisher("Electronic Arts"))),
    ("Battle.net", || Ok(scan_publisher("Blizzard Entertainment"))),
];

/// Runs every trusted source in isolation, so one broken launcher can't sink the rest. Returns the games
/// and the names of the sources that failed.
pub fn scan_trusted_sources() -> (Vec<Game>, Vec<(&'static str, io::Error)>) {
    let mut games = Vec::new();
    let mut failed = Vec::new();
    for (name, scan) in TRUSTED_SOURCES {
        match scan() {
            Ok(found) => games.extend(found),
            Err(error) => failed.push((*name, error)),
        }
    }
    (games, failed)
}

fn scan_steam() -> ScanResult {
    match registry_string(HKEY_CURRENT_USER, STEAM_KEY, "SteamPath") {
        Some(path) => scan_steam_at(Path::new(&path)),
        None => Ok(Vec::new()),
    }
}

/// Scans a specific Steam install. Split out so it can be tested against a made-up one.
pub fn scan_steam_at(steam: &Path) -> ScanResult {
    let mut libraries = vec![steam.to_owned()];
    let folders_file = steam.join("steamapps").join("libraryfolders.vdf");
    if folders_file.exists() {
        libraries.extend(parsers::steam_library_paths(&read_text(&folders_file)?).into_iter().map(PathBuf::from));
    }

    // The main install is usually listed again in libraryfolders.vdf, so dedupe by app id.
    let mut seen = HashSet::new();
    let mut games = Vec::new();
    for library in libraries {
        let Ok(entries) = std::fs::read_dir(library.join("steamapps")) else { continue };
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !file.starts_with("appmanifest_") || !file.ends_with(".acf") {
                continue;
            }
            let (Some(app_id), Some(name)) = parsers::steam_app_state(&read_text(&entry.path())?) else { continue };
            if app_id == STEAM_REDISTRIBUTABLES || !seen.insert(app_id.clone()) {
                continue;
            }
            let mut game = Game::new(name, format!("{STEAM_URI_PREFIX}{app_id}"));
            game.artwork_path = steam_artwork(steam, &app_id).map(|p| p.to_string_lossy().into_owned());
            games.push(game);
        }
    }
    Ok(games)
}

/// Current clients nest cached art in a folder per app. Older ones kept it flat.
fn steam_artwork(steam: &Path, app_id: &str) -> Option<PathBuf> {
    let cache = steam.join("appcache").join("librarycache");
    [cache.join(app_id).join("library_600x900.jpg"), cache.join(format!("{app_id}_library_600x900.jpg"))]
        .into_iter()
        .find(|p| p.exists())
}

fn scan_epic() -> ScanResult {
    let manifests = crate::paths::program_data().join(r"Epic\EpicGamesLauncher\Data\Manifests");
    let Ok(entries) = std::fs::read_dir(manifests) else { return Ok(Vec::new()) };
    let mut games = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("item")) {
            games.extend(parsers::epic_manifest(&read_text(&path)?));
        }
    }
    Ok(games)
}

fn scan_riot() -> ScanResult {
    let manifest = crate::paths::program_data().join(r"Riot Games\RiotClientInstalls.json");
    if !manifest.exists() {
        return Ok(Vec::new());
    }
    Ok(parsers::riot_installs(&read_text(&manifest)?))
}

struct InstalledProgram {
    name: String,
    publisher: String,
    location: String,
}

fn installed_programs() -> Vec<InstalledProgram> {
    [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ]
    .iter()
    .flat_map(|root| registry_subkeys(HKEY_LOCAL_MACHINE, root).into_iter().map(move |sub| format!(r"{root}\{sub}")))
    .filter_map(|key| {
        let read = |name| registry_string(HKEY_LOCAL_MACHINE, &key, name).filter(|v| !v.is_empty());
        Some(InstalledProgram {
            name: read("DisplayName")?,
            location: read("InstallLocation")?,
            publisher: read("Publisher").unwrap_or_default(),
        })
    })
    .collect()
}

/// GOG, Ubisoft, EA and Battle.net have no simple manifest, but each game registers an uninstaller.
fn scan_publisher(keyword: &str) -> Vec<Game> {
    let keyword = keyword.to_lowercase();
    installed_programs()
        .into_iter()
        .filter(|p| p.publisher.to_lowercase().contains(&keyword))
        .filter_map(|p| {
            let exe = likely_game_executable(Path::new(p.location.trim_matches('"')))?;
            Some(Game::new(p.name, exe.to_string_lossy()))
        })
        .collect()
}

/// What "Find More Games" searches. No directory means the usual locations plus the Xbox app.
pub fn scan_candidates(directory: Option<&str>, recursive: bool) -> Vec<Game> {
    match directory {
        None => {
            let mut games = standalone::scan_default_locations();
            games.extend(scan_xbox());
            games
        }
        Some(dir) if recursive => standalone::scan_recursive(&[dir.into()]),
        Some(dir) => standalone::scan_shallow(&[dir.into()]),
    }
}

/// MicrosoftGame.config is the marker the Xbox toolchain puts in every game package. Without that filter
/// this lists every Store app. Start-menu names are preferred because manifests often hold an unresolved
/// `ms-resource:` reference.
const XBOX_SCRIPT: &str = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$startApps = @{}
Get-StartApps | ForEach-Object { $startApps[$_.AppID] = $_.Name }
Get-AppxPackage | Where-Object { -not $_.IsFramework -and -not $_.IsResourcePackage -and $_.SignatureKind -ne 'System' } | ForEach-Object {
    if (-not $_.InstallLocation) { return }
    $manifestPath = Join-Path $_.InstallLocation 'AppxManifest.xml'
    if (-not (Test-Path $manifestPath)) { return }
    if (-not (Test-Path (Join-Path $_.InstallLocation 'MicrosoftGame.config'))) { return }
    try {
        $manifest = [xml](Get-Content $manifestPath -ErrorAction Stop)
        $appId = $manifest.Package.Applications.Application | Select-Object -First 1 -ExpandProperty Id
        if (-not $appId) { return }
        $title = $startApps["$($_.PackageFamilyName)!$appId"]
        if (-not $title) { $title = $manifest.Package.Properties.DisplayName }
        if (-not $title -or $title.StartsWith('ms-resource:')) { return }
        [PSCustomObject]@{ Title = $title; PackageFamilyName = $_.PackageFamilyName; AppId = $appId }
    } catch { }
} | ConvertTo-Json -Compress
"#;

/// Xbox app, Game Pass and Store games. Missing or blocked PowerShell just means none found.
pub fn scan_xbox() -> Vec<Game> {
    Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", XBOX_SCRIPT])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|out| parsers::xbox_packages(&String::from_utf8_lossy(&out.stdout)))
        .unwrap_or_default()
}

fn read_text(path: &Path) -> io::Result<String> {
    Ok(String::from_utf8_lossy(&std::fs::read(path)?).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_a_steam_install() {
        let dir = tempfile::tempdir().unwrap();
        let steam = dir.path().join("Steam");
        let second = dir.path().join("Library2");
        let manifest = |lib: &Path, id: &str, name: &str| {
            let apps = lib.join("steamapps");
            std::fs::create_dir_all(&apps).unwrap();
            std::fs::write(apps.join(format!("appmanifest_{id}.acf")), format!("\"appid\" \"{id}\"\n\"name\" \"{name}\""))
                .unwrap();
        };
        manifest(&steam, "400", "Portal");
        manifest(&steam, "228980", "Steamworks Common Redistributables");
        manifest(&second, "400", "Portal");
        manifest(&second, "620", "Portal 2");
        let esc = |p: &Path| p.to_string_lossy().replace('\\', "\\\\");
        std::fs::write(
            steam.join("steamapps").join("libraryfolders.vdf"),
            format!("\"path\" \"{}\"\n\"path\" \"{}\"", esc(&steam), esc(&second)),
        )
        .unwrap();
        let art = steam.join("appcache").join("librarycache").join("620");
        std::fs::create_dir_all(&art).unwrap();
        std::fs::write(art.join("library_600x900.jpg"), [0u8]).unwrap();

        let games = scan_steam_at(&steam).unwrap();
        assert_eq!(games.len(), 2);
        let portal2 = games.iter().find(|g| g.title == "Portal 2").unwrap();
        assert_eq!(portal2.executable_path, "steam://rungameid/620");
        assert!(portal2.artwork_path.is_some());
    }
}
