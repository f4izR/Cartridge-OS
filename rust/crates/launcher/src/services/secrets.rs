//! Saved sign-ins, and the one-time codes that signing in without a secret (PKCE) needs.

use cartridge_core::paths;
use serde::{de::DeserializeOwned, Serialize};
use sha2::{Digest, Sha256};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};

pub fn load<T: DeserializeOwned>(file: &str) -> Option<T> {
    serde_json::from_slice(&crypt(&std::fs::read(paths::data_dir().join(file)).ok()?, false)?).ok()
}

/// Encrypted for this Windows user, since tokens give access to an account.
pub fn save<T: Serialize>(file: &str, value: &T) {
    let saved = serde_json::to_vec(value).ok().and_then(|json| crypt(&json, true)).is_some_and(|secret| {
        std::fs::create_dir_all(paths::data_dir()).and_then(|()| std::fs::write(paths::data_dir().join(file), secret)).is_ok()
    });
    if !saved {
        paths::append_log("sign-in.log", &format!("couldn't save {file}"));
    }
}

pub fn is_saved(file: &str) -> bool {
    paths::data_dir().join(file).is_file()
}

pub fn forget(file: &str) {
    let _ = std::fs::remove_file(paths::data_dir().join(file));
}

fn crypt(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if protect {
            CryptProtectData(&input, PCWSTR::null(), None, None, None, 0, &mut output).ok()?;
        } else {
            CryptUnprotectData(&input, None, None, None, None, 0, &mut output).ok()?;
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(output.pbData as _)));
        Some(bytes)
    }
}

/// 64 unguessable characters.
pub fn random_text() -> String {
    let mut bytes = [0u8; 48];
    getrandom::fill(&mut bytes).expect("Windows always has random numbers");
    base64_url(&bytes)
}

/// What to send ahead of a PKCE verifier.
pub fn challenge(verifier: &str) -> String {
    base64_url(&Sha256::digest(verifier.as_bytes()))
}

fn base64_url(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let group = chunk.iter().enumerate().fold(0u32, |g, (i, &b)| g | (b as u32) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(DIGITS[(group >> (18 - 6 * i)) as usize & 63] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_matches_the_standard() {
        // The example from RFC 7636.
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(base64_url(b"a"), "YQ");
        assert_eq!(base64_url(b"ab"), "YWI");
        let verifier = random_text();
        assert!((43..=128).contains(&verifier.len()) && verifier != random_text());
    }

    #[test]
    fn saved_encrypted() {
        let hidden = crypt(b"a secret token", true).unwrap();
        assert!(!hidden.windows(6).any(|w| w == b"secret"));
        assert_eq!(crypt(&hidden, false).unwrap(), b"a secret token");
        assert!(crypt(b"garbage", false).is_none());

        crate::test_data_dir();
        save("test.dat", &vec![1, 2]);
        assert_eq!(load::<Vec<i32>>("test.dat"), Some(vec![1, 2]));
        forget("test.dat");
        assert_eq!(load::<Vec<i32>>("test.dat"), None);
    }
}
