use super::raw_controller::RawControllerSource;
use super::{Action, ControllerKind};
use std::ops::{BitAnd, BitOr, BitOrAssign};
use std::time::{Duration, Instant};
use windows::core::{s, w, PCSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Input::XboxController::{
    XInputGetBatteryInformation, BATTERY_DEVTYPE_GAMEPAD, BATTERY_LEVEL, BATTERY_TYPE_DISCONNECTED,
    BATTERY_TYPE_UNKNOWN, BATTERY_TYPE_WIRED, XINPUT_BATTERY_INFORMATION, XINPUT_STATE,
};

const POLL_INTERVAL: Duration = Duration::from_millis(33);
const FIRST_REPEAT: Duration = Duration::from_millis(400);
const REPEAT: Duration = Duration::from_millis(130);
const BATTERY_INTERVAL: Duration = Duration::from_secs(10);
const LEFT_DEADZONE: i16 = 12000;
const RIGHT_DEADZONE: i16 = 13000;
/// Half-pressed. Deliberately stiffer than the combo below, since this one clicks the mouse.
const CLICK_THRESHOLD: u8 = 128;
const COMBO_THRESHOLD: u8 = 40;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PadEvent {
    Action(Action),
    Connected(Option<ControllerKind>),
    Battery(Option<u8>),
    /// Right stick past its deadzone, sent on every poll. -1..1, +y up.
    RightStick(f32, f32),
    RightTrigger(bool),
    LeftTrigger(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Buttons(u16);

impl Buttons {
    pub const UP: Self = Self(0x0001);
    pub const DOWN: Self = Self(0x0002);
    pub const LEFT: Self = Self(0x0004);
    pub const RIGHT: Self = Self(0x0008);
    pub const START: Self = Self(0x0010);
    pub const BACK: Self = Self(0x0020);
    pub const LB: Self = Self(0x0100);
    pub const RB: Self = Self(0x0200);
    pub const GUIDE: Self = Self(0x0400);
    pub const A: Self = Self(0x1000);
    pub const B: Self = Self(0x2000);
    pub const X: Self = Self(0x4000);
    pub const Y: Self = Self(0x8000);

    pub const fn empty() -> Self {
        Self(0)
    }
    fn has(self, other: Self) -> bool {
        (self & other).0 != 0
    }
}
impl BitOr for Buttons {
    type Output = Self;
    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}
impl BitAnd for Buttons {
    type Output = Self;
    fn bitand(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
}
impl BitOrAssign for Buttons {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PadState {
    pub buttons: Buttons,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub left: (i16, i16),
    pub right: (i16, i16),
}

const DIRECTIONS: [(Buttons, Action); 4] = [
    (Buttons::UP, Action::Up),
    (Buttons::DOWN, Action::Down),
    (Buttons::LEFT, Action::Left),
    (Buttons::RIGHT, Action::Right),
];
const PRESSES: [(Buttons, Action); 9] = [
    (Buttons::A, Action::Confirm),
    (Buttons::B, Action::Back),
    (Buttons::X, Action::ToggleSearch),
    (Buttons::Y, Action::Secondary),
    (Buttons::BACK, Action::ToggleSettings),
    (Buttons::START, Action::Menu),
    (Buttons::GUIDE, Action::Power),
    (Buttons::LB, Action::PreviousTab),
    (Buttons::RB, Action::NextTab),
];

/// Turns raw pad states into events: edges, auto-repeat, deadzones, the trigger combo.
#[derive(Default)]
struct Translator {
    previous: Buttons,
    repeat_at: [Option<Instant>; 4],
    trigger_down: bool,
    left_down: bool,
    /// Set by the LT+RT combo until both triggers are fully released, so the combo never clicks.
    suppress_click: bool,
}

impl Translator {
    fn update(&mut self, state: PadState, now: Instant, emit: &mut impl FnMut(PadEvent)) {
        let mut buttons = state.buttons;
        let (x, y) = state.left;
        for (past, direction) in [
            (y > LEFT_DEADZONE, Buttons::UP),
            (y < -LEFT_DEADZONE, Buttons::DOWN),
            (x < -LEFT_DEADZONE, Buttons::LEFT),
            (x > LEFT_DEADZONE, Buttons::RIGHT),
        ] {
            if past {
                buttons |= direction;
            }
        }

        for (i, (button, action)) in DIRECTIONS.into_iter().enumerate() {
            if !buttons.has(button) {
                self.repeat_at[i] = None;
            } else if !self.previous.has(button) {
                emit(PadEvent::Action(action));
                self.repeat_at[i] = Some(now + FIRST_REPEAT);
            } else if self.repeat_at[i].is_none_or(|at| now >= at) {
                emit(PadEvent::Action(action));
                self.repeat_at[i] = Some(now + REPEAT);
            }
        }
        for (button, action) in PRESSES {
            if buttons.has(button) && !self.previous.has(button) {
                emit(PadEvent::Action(action));
            }
        }
        self.previous = buttons;

        let (rx, ry) = (deadzone(state.right.0, RIGHT_DEADZONE), deadzone(state.right.1, RIGHT_DEADZONE));
        if rx != 0.0 || ry != 0.0 {
            emit(PadEvent::RightStick(rx, ry));
        }

        let left_combo = state.left_trigger > COMBO_THRESHOLD;
        let right_combo = state.right_trigger > COMBO_THRESHOLD;
        if left_combo && right_combo && !self.suppress_click {
            self.suppress_click = true;
            emit(PadEvent::Action(Action::ToggleCursorLock));
        }
        if !left_combo && !right_combo {
            self.suppress_click = false;
        }
        self.set_trigger(state.right_trigger > CLICK_THRESHOLD && !self.suppress_click, emit);
        let left = state.left_trigger > CLICK_THRESHOLD && !self.suppress_click;
        if left != self.left_down {
            self.left_down = left;
            emit(PadEvent::LeftTrigger(left));
        }
    }

    fn disconnect(&mut self, emit: &mut impl FnMut(PadEvent)) {
        self.set_trigger(false, emit); // don't leave the mouse button stuck down
        *self = Self::default();
    }

    fn set_trigger(&mut self, down: bool, emit: &mut impl FnMut(PadEvent)) {
        if down != self.trigger_down {
            self.trigger_down = down;
            emit(PadEvent::RightTrigger(down));
        }
    }
}

fn deadzone(value: i16, deadzone: i16) -> f32 {
    let (value, deadzone) = (value as f32, deadzone as f32);
    if value.abs() < deadzone {
        return 0.0;
    }
    value.signum() * ((value.abs() - deadzone) / (32767.0 - deadzone)).clamp(0.0, 1.0)
}

type XInputGetState = unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32;

/// Ordinal 100 is the undocumented XInputGetStateEx, the only variant that reports the Guide button.
fn load_xinput() -> Option<XInputGetState> {
    unsafe {
        let library = LoadLibraryW(w!("xinput1_4.dll")).ok()?;
        let function = GetProcAddress(library, PCSTR(100 as *const u8)).or_else(|| GetProcAddress(library, s!("XInputGetState")))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, XInputGetState>(function))
    }
}

fn read_xinput(get_state: XInputGetState) -> Option<PadState> {
    let mut state = XINPUT_STATE::default();
    if unsafe { get_state(0, &mut state) } != 0 {
        return None;
    }
    let pad = state.Gamepad;
    Some(PadState {
        buttons: Buttons(pad.wButtons.0),
        left_trigger: pad.bLeftTrigger,
        right_trigger: pad.bRightTrigger,
        left: (pad.sThumbLX, pad.sThumbLY),
        right: (pad.sThumbRX, pad.sThumbRY),
    })
}

fn xinput_battery() -> Option<u8> {
    let mut info = XINPUT_BATTERY_INFORMATION::default();
    if unsafe { XInputGetBatteryInformation(0, BATTERY_DEVTYPE_GAMEPAD, &mut info) } != 0 {
        return None;
    }
    if [BATTERY_TYPE_DISCONNECTED, BATTERY_TYPE_WIRED, BATTERY_TYPE_UNKNOWN].contains(&info.BatteryType) {
        return None;
    }
    // XInput only reports four coarse levels.
    match info.BatteryLevel {
        BATTERY_LEVEL(0) => Some(10),
        BATTERY_LEVEL(1) => Some(35),
        BATTERY_LEVEL(2) => Some(65),
        _ => Some(100),
    }
}

/// Polls the first controller on a thread of its own for the life of the process.
pub fn start(mut emit: impl FnMut(PadEvent) + Send + 'static) {
    let _ = std::thread::Builder::new().name("gamepad".into()).spawn(move || {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        let xinput = load_xinput();
        let mut raw = RawControllerSource::default();
        let mut translator = Translator::default();
        let (mut kind, mut battery) = (None, None);
        let mut battery_due = Instant::now();
        loop {
            let now = Instant::now();
            let xinput_state = xinput.and_then(read_xinput).map(|state| (state, ControllerKind::Xbox));
            let from_xinput = xinput_state.is_some();
            let reading = xinput_state.or_else(|| raw.read());

            let new_kind = reading.map(|(_, kind)| kind);
            if new_kind != kind {
                kind = new_kind;
                battery_due = now;
                emit(PadEvent::Connected(kind));
            }
            let new_battery = match kind {
                None => None,
                Some(_) if now < battery_due => battery,
                Some(_) => {
                    battery_due = now + BATTERY_INTERVAL;
                    if from_xinput { xinput_battery() } else { raw.battery_percent() }
                }
            };
            if new_battery != battery {
                battery = new_battery;
                emit(PadEvent::Battery(battery));
            }
            match reading {
                Some((state, _)) => translator.update(state, now, &mut emit),
                None => translator.disconnect(&mut emit),
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(translator: &mut Translator, state: PadState, now: Instant) -> Vec<PadEvent> {
        let mut events = Vec::new();
        translator.update(state, now, &mut |e| events.push(e));
        events
    }

    #[test]
    fn directions_repeat_and_buttons_dont() {
        let mut t = Translator::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let held = PadState { buttons: Buttons::A, left: (0, 20000), ..Default::default() };
        assert_eq!(run(&mut t, held, at(0)), [PadEvent::Action(Action::Up), PadEvent::Action(Action::Confirm)]);
        assert_eq!(run(&mut t, held, at(300)), []);
        assert_eq!(run(&mut t, held, at(400)), [PadEvent::Action(Action::Up)]);
        assert_eq!(run(&mut t, held, at(500)), []);
        assert_eq!(run(&mut t, held, at(530)), [PadEvent::Action(Action::Up)]);
        assert_eq!(run(&mut t, PadState::default(), at(540)), []);
        assert_eq!(run(&mut t, held, at(550)).len(), 2);
    }

    #[test]
    fn both_triggers_lock_the_cursor_without_clicking() {
        let mut t = Translator::default();
        let now = Instant::now();
        let triggers = |l, r| PadState { left_trigger: l, right_trigger: r, ..Default::default() };
        assert_eq!(run(&mut t, triggers(0, 200), now), [PadEvent::RightTrigger(true)]);
        assert_eq!(run(&mut t, triggers(0, 0), now), [PadEvent::RightTrigger(false)]);
        assert_eq!(run(&mut t, triggers(50, 200), now), [PadEvent::Action(Action::ToggleCursorLock)]);
        assert_eq!(run(&mut t, triggers(0, 200), now), [], "still suppressed until both are released");
        assert_eq!(run(&mut t, triggers(0, 0), now), []);
        assert_eq!(run(&mut t, triggers(0, 200), now), [PadEvent::RightTrigger(true)]);
        assert_eq!(run(&mut t, triggers(200, 0), now), [PadEvent::RightTrigger(false), PadEvent::LeftTrigger(true)]);
        assert_eq!(run(&mut t, triggers(0, 200), now), [PadEvent::RightTrigger(true), PadEvent::LeftTrigger(false)]);
        let mut events = Vec::new();
        t.disconnect(&mut |e| events.push(e));
        assert_eq!(events, [PadEvent::RightTrigger(false)]);
    }

    #[test]
    fn deadzone_rescales_the_rest() {
        assert_eq!(deadzone(12999, 13000), 0.0);
        assert_eq!(deadzone(32767, 13000), 1.0);
        assert_eq!(deadzone(i16::MIN, 13000), -1.0);
        assert!(deadzone(20000, 13000) > 0.3);
    }
}
