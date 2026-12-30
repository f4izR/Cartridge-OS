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
    PreviousTab,
    NextTab,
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
