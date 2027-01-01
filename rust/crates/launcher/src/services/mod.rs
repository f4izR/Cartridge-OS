pub mod artwork_cache;
pub mod cleanup;
pub mod connectivity;
pub mod discord;
pub mod discord_voice;
pub mod media;
pub mod pool;
pub mod secrets;
pub mod sound;
pub mod spotify;
pub mod theme;
pub mod updates;
pub mod video;
pub mod youtube;

use std::path::PathBuf;

/// `Assets` next to the exe when installed, or the C# project's copy in a source checkout.
pub fn asset(relative: &str) -> PathBuf {
    let installed = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("Assets").join(relative)))
        .filter(|path| path.exists());
    installed.unwrap_or_else(|| {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../src/CartridgeOS.Launcher/Assets")).join(relative)
    })
}
