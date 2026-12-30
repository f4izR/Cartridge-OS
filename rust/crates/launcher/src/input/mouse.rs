use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SetCursorPos, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
};

const PIXELS_PER_TICK: f32 = 18.0;

/// Drives the real cursor from the right stick and trigger.
#[derive(Default)]
pub struct MouseEmulator {
    left_down: bool,
}

impl MouseEmulator {
    /// `x`/`y` in -1..1, with +y up.
    pub fn move_by(&self, x: f32, y: f32) {
        unsafe {
            let mut cursor = POINT::default();
            if GetCursorPos(&mut cursor).is_err() {
                return;
            }
            let (left, top) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
            let (width, height) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
            let _ = SetCursorPos(step(cursor.x, x, left, width), step(cursor.y, -y, top, height));
        }
    }

    pub fn set_left_button(&mut self, down: bool) {
        if self.left_down == down {
            return;
        }
        self.left_down = down;
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: if down { MOUSEEVENTF_LEFTDOWN } else { MOUSEEVENTF_LEFTUP },
                    ..Default::default()
                },
            },
        };
        unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    }
}

impl Drop for MouseEmulator {
    fn drop(&mut self) {
        self.set_left_button(false);
    }
}

fn step(position: i32, deflection: f32, origin: i32, extent: i32) -> i32 {
    let moved = position + (deflection * PIXELS_PER_TICK).round() as i32;
    moved.clamp(origin, origin + (extent - 1).max(0))
}

#[cfg(test)]
mod tests {
    use super::step;

    #[test]
    fn stays_on_the_virtual_desktop() {
        assert_eq!(step(100, 1.0, 0, 1920), 118);
        assert_eq!(step(100, -0.5, 0, 1920), 91);
        assert_eq!(step(1915, 1.0, 0, 1920), 1919);
        assert_eq!(step(-1910, -1.0, -1920, 3840), -1920);
    }
}
