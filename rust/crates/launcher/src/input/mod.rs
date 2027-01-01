mod gamepad;
mod glyphs;
mod mouse;
mod raw_controller;

pub use gamepad::{start as start_gamepad, PadEvent};
pub use glyphs::label;
pub use mouse::MouseEmulator;

/// Everything a button press can mean, whichever device it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    /// Y / Triangle: add a game.
    Secondary,
    /// Start / Options: the selected game's options.
    Menu,
    ToggleSettings,
    ToggleSearch,
    /// M: the music panel. Controllers use the search button for it on Home.
    Music,
    /// V: the Discord panel. Controllers use the menu button for it on Home.
    Voice,
    PreviousTab,
    NextTab,
    /// The triggers on Home: to either end of the row.
    First,
    Last,
    /// The right stick on Home.
    PreviousTrack,
    NextTrack,
    /// The Guide/PS button: overlay while a game runs, Power menu otherwise.
    Power,
    /// Both triggers together: freezes the stick-driven cursor.
    ToggleCursorLock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControllerKind {
    #[default]
    Keyboard,
    Xbox,
    PlayStation,
    Generic,
}
