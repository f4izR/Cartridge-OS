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

/// Folders that hold games rather than being named after one.
const SHELF_FOLDER_NAMES: &[&str] = &[
    "games", "my games", "program files", "program files (x86)", "downloads", "desktop", "documents", "steamapps",
    "common", "steam", "epic games", "gog games", "gog galaxy", "ea games", "riot games", "xboxgames", "content", "users",
];

/// Where a release name stops being the game's own: `Hades.v1.38-CODEX`.
const RELEASE_WORDS: &[&str] = &[
    "repack", "fitgirl", "dodi", "elamigos", "codex", "rune", "skidrow", "reloaded", "empress", "plaza", "cpy", "tenoke",
    "flt", "goldberg", "multi", "portable", "gog", "x64", "x86", "build", "update",
];

/// Names to look a game up by online, most trusted first: its title, the folder it is installed in, and
/// the title with run-together words pulled apart. These leave the PC, so never a folder further up, which
/// says more about the user than the game, nor the one named after them.
pub fn search_names(title: &str, executable_path: &str) -> Vec<String> {
    let mut names = vec![title.to_owned()];
    let on_disk = !executable_path.contains("://") && executable_path.as_bytes().get(1) == Some(&b':');
    if on_disk {
        let folders: Vec<&str> = executable_path.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
        let folders = folders.get(1..folders.len().saturating_sub(1)).unwrap_or_default();
        let personal = if folders.first().is_some_and(|f| f.eq_ignore_ascii_case("users")) { 2 } else { 0 };
        let own = folders.iter().skip(personal).rev().find(|f| !is_wrapper_folder(f));
        names.extend(own.filter(|f| !contains_ignore_case(SHELF_FOLDER_NAMES, f)).map(|f| without_release_words(f)));
    }
    names.push(words(title).join(" "));
    let mut unique: Vec<String> = Vec::new();
    for name in names {
        if !name.trim().is_empty() && !unique.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            unique.push(name);
        }
    }
    unique
}

fn without_release_words(folder: &str) -> String {
    let mut depth = 0;
    let bare: String = folder
        .chars()
        .filter(|c| {
            depth += matches!(c, '[' | '(' | '{') as i32;
            let keep = depth == 0;
            depth = (depth - matches!(c, ']' | ')' | '}') as i32).max(0);
            keep
        })
        .collect();
    let is_version = |w: &str| {
        w.strip_prefix(['v', 'V']).is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    };
    bare.split([' ', '.', '_', '-'])
        .filter(|w| !w.is_empty())
        .enumerate()
        .take_while(|(i, w)| *i == 0 || !(is_version(w) || contains_ignore_case(RELEASE_WORDS, w)))
        .map(|(_, w)| w)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Splits at anything that isn't a letter or digit, and inside `ACBlackFlag4`.
fn words(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().filter(|c| !matches!(c, '\'' | '’' | '™' | '®')).collect();
    let mut words = vec![String::new()];
    for (i, &c) in chars.iter().enumerate() {
        let previous = i.checked_sub(1).map(|i| chars[i]);
        let starts = previous.is_some_and(|p| {
            (c.is_uppercase() && (p.is_lowercase() || chars.get(i + 1).is_some_and(|n| n.is_lowercase())))
                || c.is_ascii_digit() != p.is_ascii_digit()
        });
        if starts || !c.is_alphanumeric() {
            words.push(String::new());
        }
        if c.is_alphanumeric() {
            words.last_mut().unwrap().push(c);
        }
    }
    words.retain(|w| !w.is_empty());
    words
}

/// How alike two names are, from 0 to 1: the share of words they have in common.
pub fn match_score(a: &str, b: &str) -> f32 {
    const NUMERALS: [&str; 9] = ["ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x"];
    let normal = |name: &str| -> Vec<String> {
        words(name)
            .iter()
            .map(|w| w.to_lowercase())
            .filter(|w| !matches!(w.as_str(), "the" | "of" | "and" | "a"))
            .map(|w| match NUMERALS.iter().position(|n| *n == w) {
                Some(i) => (i + 2).to_string(),
                // `Assassin`, `Assassins` and `Assassin's` are all the same.
                None if w.len() > 3 => w.trim_end_matches('s').to_owned(),
                None => w,
            })
            .collect()
    };
    let (a, mut b) = (normal(a), normal(b));
    let total = a.len() + b.len();
    if total == 0 || a.concat() == b.concat() {
        return if total == 0 { 0.0 } else { 1.0 };
    }
    let mut shared = 0;
    for word in &a {
        if let Some(i) = b.iter().position(|w| w == word) {
            b.swap_remove(i);
            shared += 1;
        }
    }
    2.0 * shared as f32 / total as f32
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
    #[test]
    fn names_to_search_for() {
        let path = r"D:\Zolim\Assassin Creed Black Flag Resynced\ACBlackFlag.exe";
        assert_eq!(search_names("ACBlackFlag", path), ["ACBlackFlag", "Assassin Creed Black Flag Resynced", "AC Black Flag"]);
        let repack = r"D:\Games\Hollow.Knight.v1.5-CODEX\bin\x64\hk.exe";
        assert_eq!(search_names("hk", repack), ["hk", "Hollow Knight"]);
        assert_eq!(search_names("X", r"C:\Users\Jane Doe\x.exe"), ["X"], "nobody's name");
        assert_eq!(search_names("X", r"C:\Users\Jane Doe\bin\x.exe"), ["X"]);
        assert_eq!(search_names("X", r"C:\Users\Jane Doe\Private\Hades\x.exe"), ["X", "Hades"]);
        assert_eq!(search_names("Hades", r"C:\Program Files\Hades [FitGirl Repack]\Hades.exe"), ["Hades"]);
        assert_eq!(search_names("Fall Guys", "steam://rungameid/1"), ["Fall Guys"]);
        assert_eq!(search_names("X", r"D:\x.exe"), ["X"]);
        assert_eq!(search_names("", ""), [""; 0]);
    }

    #[test]
    fn alike_names() {
        let full = "Assassin's Creed Black Flag Resynced";
        assert_eq!(match_score("Assassin Creed Black Flag Resynced", full), 1.0);
        assert!(match_score("AC Black Flag", "AC/DC Live: Rock Band - Track Pack") < 0.5);
        assert!(match_score("AC Black Flag", "Black Flag Rising") < 0.75);
        assert!(match_score("Zolim", full) == 0.0);
        assert_eq!(match_score("Red Dead Redemption 2", "Red Dead Redemption II"), 1.0);
        assert!(match_score("Red Dead Redemption 2", "Red Dead Redemption") < 1.0);
        assert_eq!(match_score("HollowKnight", "Hollow Knight"), 1.0);
        assert_eq!(match_score("", ""), 0.0);
    }
}
