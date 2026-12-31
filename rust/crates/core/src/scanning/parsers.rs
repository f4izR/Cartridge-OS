//! Pure parsers for each launcher's on-disk formats.

use super::names;
use crate::models::Game;
use serde_json::Value;

/// `path` entries of Steam's `libraryfolders.vdf`.
pub fn steam_library_paths(vdf: &str) -> Vec<String> {
    quoted_values(vdf, "path").map(unescape_vdf).collect()
}

/// `(appid, name)` from an `appmanifest_*.acf`.
pub fn steam_app_state(acf: &str) -> (Option<String>, Option<String>) {
    let app_id = quoted_values(acf, "appid").next().map(str::to_owned);
    let name = quoted_values(acf, "name").next().map(unescape_vdf);
    (app_id, name)
}

/// Every value `V` in `"key"  "V"`. Just enough of Valve's KeyValue format for the two files read here.
fn quoted_values<'a>(text: &'a str, key: &str) -> impl Iterator<Item = &'a str> {
    let needle = format!("\"{key}\"");
    let mut rest = text;
    std::iter::from_fn(move || loop {
        let at = rest.find(&needle)?;
        rest = &rest[at + needle.len()..];
        let Some(value) = rest.trim_start().strip_prefix('"') else { continue };
        let end = value.find('"')?;
        rest = &value[end + 1..];
        return Some(&value[..end]);
    })
}

fn unescape_vdf(value: &str) -> String {
    value.replace(r"\\", r"\")
}

fn non_empty<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str().filter(|s| !s.is_empty())
}

/// One Epic `*.item` manifest.
pub fn epic_manifest(json: &str) -> Option<Game> {
    let root: Value = serde_json::from_str(json).ok()?;
    let install = non_empty(&root, "InstallLocation")?;
    let exe = non_empty(&root, "LaunchExecutable")?;
    let path = std::path::Path::new(install).join(exe);
    Some(Game::new(non_empty(&root, "DisplayName")?, path.to_string_lossy()))
}

/// `RiotClientInstalls.json`. Every Riot game launches through the one shared client exe.
pub fn riot_installs(json: &str) -> Vec<Game> {
    let Ok(root) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    let (Some(client), Some(installs)) =
        (non_empty(&root, "rc_default"), root.get("associated_client").and_then(Value::as_object))
    else {
        return Vec::new();
    };
    let client = client.replace('/', r"\");
    installs
        .keys()
        .map(|path| names::title_from_path(path))
        .filter(|title| !title.is_empty())
        .map(|title| Game::new(title, client.clone()))
        .collect()
}

/// Output of the Xbox/Store PowerShell script. `ConvertTo-Json` writes a bare object for a single result.
pub fn xbox_packages(json: &str) -> Vec<Game> {
    let entries = match serde_json::from_str(json.trim_start_matches('\u{feff}')) {
        Ok(Value::Array(entries)) => entries,
        Ok(entry) => vec![entry],
        Err(_) => return Vec::new(),
    };
    entries
        .iter()
        .filter_map(|e| {
            let family = non_empty(e, "PackageFamilyName")?;
            let app = non_empty(e, "AppId")?;
            Some(Game::new(non_empty(e, "Title")?, format!(r"shell:appsFolder\{family}!{app}")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_files() {
        let folders = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t}\n}";
        assert_eq!(steam_library_paths(folders), [r"C:\Program Files (x86)\Steam", r"D:\SteamLibrary"]);

        let app = "\"AppState\"\n{\n\t\"appid\"\t\t\"400\"\n\t\"Universe\"\t\t\"1\"\n\t\"name\"\t\t\"Portal\"\n}";
        assert_eq!(steam_app_state(app), (Some("400".into()), Some("Portal".into())));
        assert_eq!(steam_app_state("not vdf at all"), (None, None));
        assert_eq!(steam_app_state("\"appid\" \"unterminated"), (None, None));
        assert_eq!(steam_app_state("\"name\" { \"name\" \"Real\" }").1.as_deref(), Some("Real"));
    }

    #[test]
    fn epic_manifests() {
        let game = epic_manifest(
            r#"{"DisplayName":"Fortnite","InstallLocation":"C:\\Program Files\\Epic Games\\Fortnite",
                "LaunchExecutable":"FortniteGame\\Binaries\\Win64\\FortniteClient-Win64-Shipping.exe"}"#,
        )
        .unwrap();
        assert_eq!(game.title, "Fortnite");
        assert_eq!(
            game.executable_path,
            r"C:\Program Files\Epic Games\Fortnite\FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe"
        );
        assert!(epic_manifest("not json at all").is_none());
        assert!(epic_manifest(r#"{"DisplayName":"Missing fields"}"#).is_none());
    }

    #[test]
    fn riot_manifest() {
        let games = riot_installs(
            r#"{"rc_default":"C:/Riot Games/Riot Client/RiotClientServices.exe","associated_client":{
                "C:/Riot Games/League of Legends/Game/":"x","C:/Riot Games/VALORANT/live/":"x"}}"#,
        );
        let mut titles: Vec<_> = games.iter().map(|g| g.title.as_str()).collect();
        titles.sort();
        assert_eq!(titles, ["League of Legends", "VALORANT"]);
        assert!(games.iter().all(|g| g.executable_path == r"C:\Riot Games\Riot Client\RiotClientServices.exe"));
        assert!(riot_installs("not json").is_empty());
        assert!(riot_installs("{}").is_empty());
    }

    #[test]
    fn xbox_output() {
        let many = xbox_packages(
            r#"[{"Title":"Sea of Thieves","PackageFamilyName":"MicrosoftStudios.SeaofThieves_8wekyb3d8bbwe","AppId":"SeaOfThieves"},
                {"Title":"Forza Horizon 5","PackageFamilyName":"Microsoft.ForzaHorizon5_8wekyb3d8bbwe","AppId":"App"}]"#,
        );
        assert_eq!(many.len(), 2);
        assert_eq!(
            many[0].executable_path,
            r"shell:appsFolder\MicrosoftStudios.SeaofThieves_8wekyb3d8bbwe!SeaOfThieves"
        );
        assert_eq!(xbox_packages(r#"{"Title":"Halo","PackageFamilyName":"a","AppId":"b"}"#).len(), 1);
        for bad in ["", "not json", r#"{"Title":"missing fields"}"#] {
            assert!(xbox_packages(bad).is_empty());
        }
    }
}
