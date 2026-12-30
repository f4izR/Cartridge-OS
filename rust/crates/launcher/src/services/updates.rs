use crate::platform::shell;
use cartridge_core::artwork::http_agent;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{Error, Read, Write};
use std::path::Path;
use std::time::Duration;

const VERSION_URL: &str = "https://raw.githubusercontent.com/f4izR/Cartridge-OS/main/version.json";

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

/// The published release if it is newer than this build. Any failure counts as "no update".
pub fn check() -> Option<UpdateInfo> {
    let json = http_agent(Duration::from_secs(5)).get(VERSION_URL).call().ok()?.body_mut().read_to_string().ok()?;
    newer_release(&json, env!("CARGO_PKG_VERSION"))
}

fn newer_release(json: &str, current: &str) -> Option<UpdateInfo> {
    let info: UpdateInfo = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    (parse_version(&info.version)? > parse_version(current)?).then_some(info)
}

fn parse_version(text: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = text.trim().split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    (2..=4).contains(&parts.len()).then(|| [parts[0], parts[1], parts.get(2).copied().unwrap_or(0)])
}

/// Downloads the installer, checks its hash and starts it.
pub fn download_and_run(info: &UpdateInfo) -> std::io::Result<()> {
    let url = info.download_url.as_deref().filter(|u| u.starts_with("https://")).ok_or(Error::other("no download URL"))?;
    // The version comes from the network and ends up in a file name.
    let version = parse_version(&info.version).ok_or(Error::other("bad version"))?.map(|n| n.to_string()).join(".");
    let path = std::env::temp_dir().join(format!("CartridgeOS-Setup-{version}.exe"));
    let mut response = http_agent(Duration::from_secs(300)).get(url).call().map_err(Error::other)?;
    save_verified(&mut response.body_mut().as_reader(), info.sha256.as_deref(), &path)?;
    shell::open(&path.to_string_lossy(), None, false).map_err(Error::other)?;
    Ok(())
}

/// Never leaves a file behind whose hash doesn't match.
fn save_verified(body: &mut impl Read, sha256: Option<&str>, path: &Path) -> std::io::Result<()> {
    let result = (|| {
        let mut file = std::fs::File::create(path)?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; 1 << 16];
        loop {
            let read = body.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            file.write_all(&buffer[..read])?;
        }
        let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        match sha256.filter(|s| !s.is_empty()) {
            Some(expected) if !expected.eq_ignore_ascii_case(&actual) => {
                Err(Error::other("the downloaded installer failed hash verification"))
            }
            _ => Ok(()),
        }
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(path);
    }
    result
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
    }

    #[test]
    fn rejects_a_tampered_installer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("setup.exe");
        let hash = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"; // sha256("abc")
        save_verified(&mut &b"abc"[..], Some(hash), &path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"abc");
        assert!(save_verified(&mut &b"abd"[..], Some(hash), &path).is_err());
        assert!(!path.exists());
    }
}
