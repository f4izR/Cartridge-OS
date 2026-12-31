//! Finding and downloading new versions. The background service downloads and installs them, since it may
//! write to Program Files without asking; the launcher tells it when, and shows how far it is.

use crate::artwork::http_agent;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Error, Read, Write};
use std::path::Path;
use std::time::Duration;

/// Where releases come from. Only a build made for trying out updates can point somewhere else.
const TEST_SERVER: Option<&str> = option_env!("CARTRIDGEOS_TEST_UPDATES");
const VERSION_URL: &str = "https://raw.githubusercontent.com/f4izR/Cartridge-OS/main/version.json";
const DOWNLOADS: &str = "https://github.com/f4izR/Cartridge-OS/releases/";
/// A slow connection may take its time.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(2 * 60 * 60);

/// What the launcher can ask the service. None of them takes anything along, so no program can use the
/// service to run a file of its own.
pub const STATUS: &str = "UpdateStatus";
pub const DOWNLOAD: &str = "DownloadUpdate";
/// Answers with the installer's process id.
pub const INSTALL: &str = "InstallUpdate";

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct UpdateInfo {
    #[serde(alias = "Version")]
    pub version: String,
    #[serde(alias = "ReleaseUrl", alias = "releaseUrl")]
    pub release_url: String,
    #[serde(default, alias = "DownloadUrl", alias = "downloadUrl")]
    pub download_url: Option<String>,
    #[serde(default, alias = "Sha256")]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub enum UpdateState {
    #[default]
    Idle,
    /// `total` is 0 while unknown.
    Downloading { version: String, done: u64, total: u64 },
    /// Downloaded and checked.
    Ready { version: String },
    /// `retry` if it is worth trying again unasked.
    Failed { version: String, message: String, retry: bool },
}

impl UpdateInfo {
    /// The installer's address and hash, if it can be installed unattended: it has to be one of our own
    /// releases, with a hash to check it against.
    pub fn installer(&self) -> Option<(&str, &str)> {
        let url = self.download_url.as_deref().filter(|u| u.starts_with(TEST_SERVER.unwrap_or(DOWNLOADS)) && !u.contains(".."))?;
        let hash = self.sha256.as_deref().filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
        Some((url, hash))
    }
}

/// The published release if it is newer than this build. Any failure counts as "no update".
pub fn check() -> Option<UpdateInfo> {
    let url = TEST_SERVER.map_or(VERSION_URL.to_owned(), |server| format!("{server}version.json"));
    let json = http_agent(Duration::from_secs(10)).get(&url).call().ok()?.body_mut().read_to_string().ok()?;
    newer_release(&json, env!("CARGO_PKG_VERSION"))
}

fn newer_release(json: &str, current: &str) -> Option<UpdateInfo> {
    let info: UpdateInfo = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    (parse_version(&info.version)? > parse_version(current)?).then_some(info)
}

pub fn is_newer(version: &str) -> bool {
    parse_version(version) > parse_version(env!("CARGO_PKG_VERSION"))
}

/// The version as plain numbers. It comes from the network and ends up in a file name.
pub fn file_version(version: &str) -> Option<String> {
    Some(parse_version(version)?.map(|n| n.to_string()).join("."))
}

fn parse_version(text: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = text.trim().split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    (2..=4).contains(&parts.len()).then(|| [parts[0], parts[1], parts.get(2).copied().unwrap_or(0)])
}

/// Tells `progress` how many bytes it has, and of how many.
pub fn download(url: &str, sha256: Option<&str>, path: &Path, progress: impl FnMut(u64, u64)) -> std::io::Result<()> {
    let mut response = http_agent(DOWNLOAD_TIMEOUT).get(url).call().map_err(Error::other)?;
    if !response.status().is_success() {
        return Err(Error::other(format!("the server answered {}", response.status())));
    }
    let total = response.body().content_length().unwrap_or(0);
    save_verified(&mut response.body_mut().as_reader(), sha256, path, total, progress)
}

/// Never leaves a file behind whose hash doesn't match.
fn save_verified(body: &mut impl Read, sha256: Option<&str>, path: &Path, total: u64, mut progress: impl FnMut(u64, u64)) -> std::io::Result<()> {
    let result = (|| {
        let mut file = std::fs::File::create(path)?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; 1 << 16];
        let mut done = 0;
        loop {
            let read = body.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            file.write_all(&buffer[..read])?;
            done += read as u64;
            progress(done, total);
        }
        file.sync_all()?;
        match sha256.filter(|s| !s.is_empty()) {
            Some(expected) if !expected.eq_ignore_ascii_case(&hex(hasher)) => Err(Error::other("the download was damaged")),
            _ => Ok(()),
        }
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(path);
    }
    result
}

pub fn hash_of(mut file: impl Read) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    Ok(hex(hasher))
}

fn hex(hasher: Sha256) -> String {
    hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_only_newer_versions() {
        let json = r#"{"version":"1.10.0","releaseUrl":"https://example.com","sha256":"ab"}"#;
        let info = newer_release(json, "1.9.3").unwrap();
        assert_eq!((info.version.as_str(), info.download_url, info.sha256.as_deref()), ("1.10.0", None, Some("ab")));
        assert!(newer_release(json, "1.10.0").is_none());
        assert!(newer_release(r#"{"Version":"2.0","ReleaseUrl":"x"}"#, "1.10.0").is_some());
        assert!(newer_release(r#"{"Version":"soon","ReleaseUrl":"x"}"#, "1.0.0").is_none());
        assert!(newer_release("404", "1.0.0").is_none());
        assert_eq!(file_version("2.1").as_deref(), Some("2.1.0"));
        assert_eq!(file_version(r"..\..\1.2"), None);
    }

    #[test]
    fn installs_unattended_only_what_we_published() {
        let info = |url: &str, hash: &str| UpdateInfo {
            version: "9.0.0".into(),
            release_url: String::new(),
            download_url: Some(url.into()),
            sha256: Some(hash.into()),
        };
        let (ours, hash) = (format!("{DOWNLOADS}latest/download/CartridgeOS-Setup.exe"), "a1".repeat(32));
        assert!(info(&ours, &hash).installer().is_some());
        assert!(info(&ours, "").installer().is_none(), "nothing to check it against");
        assert!(info(&ours, &"zz".repeat(32)).installer().is_none());
        for other in ["https://example.com/setup.exe", "https://github.com/f4izR/Cartridge-OS/releases/../../evil/x.exe", "http://github.com/f4izR/Cartridge-OS/releases/x.exe"] {
            assert!(info(other, &hash).installer().is_none(), "{other}");
        }
    }

    #[test]
    fn rejects_a_tampered_installer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("setup.exe");
        let hash = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"; // sha256("abc")
        let mut seen = Vec::new();
        save_verified(&mut &b"abc"[..], Some(hash), &path, 3, |done, total| seen.push((done, total))).unwrap();
        assert_eq!(seen, [(3, 3)]);
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        assert!(hash_of(&b"abc"[..]).unwrap().eq_ignore_ascii_case(hash));
        assert!(save_verified(&mut &b"abd"[..], Some(hash), &path, 3, |_, _| {}).is_err());
        assert!(!path.exists());
    }
}
