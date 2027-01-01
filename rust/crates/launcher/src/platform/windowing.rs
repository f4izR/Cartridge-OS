use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindowVisible,
    SetForegroundWindow, ShowWindow, GW_OWNER, SW_RESTORE,
};

/// True when one of our windows (or nothing at all) has the foreground.
pub fn foreground_is_ours() -> bool {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.is_invalid() {
            return true;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(foreground, Some(&mut pid));
        pid == std::process::id()
    }
}

/// Whether a game, film or presentation fills the screen, or Windows is locked.
pub fn is_busy_fullscreen() -> bool {
    let state = unsafe { SHQueryUserNotificationState() };
    matches!(state, Ok(QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE | QUNS_NOT_PRESENT))
}

/// Brings a window of ours to the front even while another program has the keyboard. Windows only allows that
/// to whoever the keyboard belongs to, so for a moment the two share it.
pub fn take_foreground(hwnd: HWND) {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground == hwnd {
            return;
        }
        let (own, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(foreground, None));
        // Sharing with a program that hangs would hang this one too.
        let attached = other != 0 && other != own && !IsHungAppWindow(foreground).as_bool() && AttachThreadInput(own, other, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
        if attached {
            let _ = AttachThreadInput(own, other, false);
        }
    }
}

/// Bounds in physical pixels of the monitor showing the foreground window.
pub fn foreground_monitor() -> RECT {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut info);
    }
    info.rcMonitor
}

/// Titles of the browser windows that are open. Each is named after its current tab.
pub fn browser_titles() -> Vec<String> {
    unsafe extern "system" fn collect(hwnd: HWND, out: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd).as_bool() {
            let mut buffer = [0u16; 256];
            let class = GetClassNameW(hwnd, &mut buffer) as usize;
            let class = String::from_utf16_lossy(&buffer[..class]);
            if class == "Chrome_WidgetWin_1" || class == "MozillaWindowClass" {
                let length = GetWindowTextW(hwnd, &mut buffer) as usize;
                (*(out.0 as *mut Vec<String>)).push(String::from_utf16_lossy(&buffer[..length]));
            }
        }
        true.into()
    }
    let mut titles: Vec<String> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut titles as *mut _ as isize));
    }
    titles.retain(|t| !t.is_empty());
    titles
}

/// The first visible, unowned top-level window belonging to any of `pids`, tried in order.
pub fn main_window(pids: &[u32]) -> Option<HWND> {
    if pids.is_empty() {
        return None;
    }
    unsafe extern "system" fn collect(hwnd: HWND, out: LPARAM) -> BOOL {
        let found = &mut *(out.0 as *mut Vec<(u32, HWND)>);
        if IsWindowVisible(hwnd).as_bool() && GetWindow(hwnd, GW_OWNER).map_or(true, |o| o.is_invalid()) {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            found.push((pid, hwnd));
        }
        true.into()
    }
    let mut found: Vec<(u32, HWND)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut found as *mut _ as isize));
    }
    pids.iter().find_map(|pid| found.iter().find(|(p, _)| p == pid).map(|&(_, hwnd)| hwnd))
}

pub fn bring_to_front(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Windows 11 rounded corners. Older versions ignore the attribute.
pub fn round_corners(hwnd: HWND) {
    unsafe {
        let preference = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &preference as *const _ as *const _,
            size_of_val(&preference) as u32,
        );
    }
}
