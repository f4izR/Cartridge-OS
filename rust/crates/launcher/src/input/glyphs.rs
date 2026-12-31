use super::{Action, ControllerKind};

/// The name printed on the button that triggers `action`, for on-screen hints.
pub fn label(kind: ControllerKind, action: Action) -> &'static str {
    use Action::*;
    let [confirm, back, secondary, menu, settings, search, power, previous, next] = match kind {
        ControllerKind::Xbox => ["A", "B", "Y", "Menu", "View", "X", "Xbox", "LB", "RB"],
        ControllerKind::PlayStation => ["✕", "○", "△", "Options", "Share", "□", "PS", "L1", "R1"],
        ControllerKind::Generic => ["1", "2", "4", "Menu", "Select", "3", "Guide", "LB", "RB"],
        ControllerKind::Keyboard => ["Enter", "Esc", "Insert", "Menu", "Tab", "", "F4", "Q", "E"],
    };
    match action {
        Confirm => confirm,
        Back => back,
        Secondary => secondary,
        Menu => menu,
        ToggleSettings => settings,
        ToggleSearch => search,
        Music if kind == ControllerKind::Keyboard => "M",
        Music => search,
        Voice if kind == ControllerKind::Keyboard => "V",
        Voice => menu,
        Power => power,
        PreviousTab => previous,
        NextTab => next,
        Up | Down | Left | Right | ToggleCursorLock => "",
    }
}
