//! Everything in Cartridge OS that has no UI: the game library, settings, launcher scanners,
//! artwork downloads and the named-pipe IPC shared by the launcher and the background service.

pub mod artwork;
pub mod database;
pub mod ipc;
pub mod models;
pub mod paths;
pub mod scanning;
pub mod settings;
pub mod updates;
pub mod winutil;

pub use database::GameDatabase;
pub use models::Game;
pub use settings::{AppSettings, MusicAppEntry};
