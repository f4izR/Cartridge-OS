//! Controllers XInput can't see, PlayStation pads above all, read through Windows.Gaming.Input.

use super::gamepad::{Buttons, PadState};
use super::ControllerKind;
use windows::Gaming::Input::{GameControllerSwitchPosition as Switch, RawGameController};

const SONY_VENDOR_ID: u16 = 0x054C;

#[derive(Default)]
pub struct RawControllerSource {
    pad: Option<RawGameController>,
}

impl RawControllerSource {
    pub fn read(&mut self) -> Option<(PadState, ControllerKind)> {
        self.pad = first_controller();
        let pad = self.pad.as_ref()?;
        let kind = match pad.HardwareVendorId().ok()? {
            SONY_VENDOR_ID => ControllerKind::PlayStation,
            _ => ControllerKind::Generic,
        };
        let mut buttons = vec![false; pad.ButtonCount().ok()? as usize];
        let mut switches = vec![Switch::Center; pad.SwitchCount().ok()? as usize];
        let mut axes = vec![0f64; pad.AxisCount().ok()? as usize];
        pad.GetCurrentReading(&mut buttons, &mut switches, &mut axes).ok()?;
        Some((translate(&buttons, switches.first().copied(), &axes), kind))
    }

    pub fn battery_percent(&self) -> Option<u8> {
        let report = self.pad.as_ref()?.TryGetBatteryReport().ok()?;
        let remaining = report.RemainingCapacityInMilliwattHours().ok()?.Value().ok()?;
        let full = report.FullChargeCapacityInMilliwattHours().ok()?.Value().ok()?;
        (full > 0).then(|| (100.0 * remaining as f64 / full as f64).clamp(0.0, 100.0) as u8)
    }
}

fn first_controller() -> Option<RawGameController> {
    let pads = RawGameController::RawGameControllers().ok()?;
    (pads.Size().ok()? > 0).then(|| pads.GetAt(0).ok()).flatten()
}

/// DualShock/DualSense layout, which most DirectInput pads copy.
fn translate(buttons: &[bool], switch: Option<Switch>, axes: &[f64]) -> PadState {
    let mut held = Buttons::empty();
    let map = [
        (0, Buttons::X),
        (1, Buttons::A),
        (2, Buttons::B),
        (3, Buttons::Y),
        (4, Buttons::LB),
        (5, Buttons::RB),
        (8, Buttons::BACK),
        (9, Buttons::START),
        (12, Buttons::GUIDE),
    ];
    for (index, button) in map {
        if buttons.get(index) == Some(&true) {
            held |= button;
        }
    }
    if let Some(s) = switch {
        if matches!(s, Switch::Up | Switch::UpLeft | Switch::UpRight) {
            held |= Buttons::UP;
        }
        if matches!(s, Switch::Down | Switch::DownLeft | Switch::DownRight) {
            held |= Buttons::DOWN;
        }
        if matches!(s, Switch::Left | Switch::UpLeft | Switch::DownLeft) {
            held |= Buttons::LEFT;
        }
        if matches!(s, Switch::Right | Switch::UpRight | Switch::DownRight) {
            held |= Buttons::RIGHT;
        }
    }
    // Axes run 0..1 and rest at 0.5. An axis the pad doesn't have reads as centred.
    let stick = |index: usize, sign: f64| {
        axes.get(index).map_or(0, |v| ((v * 2.0 - 1.0) * sign * 32767.0) as i16)
    };
    let trigger = |index: usize| axes.get(index).map_or(0, |v| (v * 255.0) as u8);
    PadState {
        buttons: held,
        left_trigger: trigger(3),
        right_trigger: trigger(4),
        left: (stick(0, 1.0), stick(1, -1.0)),
        right: (stick(2, 1.0), stick(5, -1.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_a_playstation_pad() {
        let mut buttons = [false; 13];
        buttons[1] = true;
        buttons[12] = true;
        let state = translate(&buttons, Some(Switch::UpLeft), &[1.0, 0.0, 0.5, 0.0, 1.0, 0.5]);
        assert_eq!(state.buttons, Buttons::A | Buttons::GUIDE | Buttons::UP | Buttons::LEFT);
        assert_eq!(state.left, (32767, 32767));
        assert_eq!(state.right, (0, 0));
        assert_eq!((state.left_trigger, state.right_trigger), (0, 255));
        assert_eq!(translate(&[], None, &[]), PadState::default());
    }
}
