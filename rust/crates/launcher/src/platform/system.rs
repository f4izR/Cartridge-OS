use cartridge_core::winutil::wide;
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

/// Held for the life of the process. Windows releases the mutex when the process ends, however it ends.
pub struct SingleInstance(#[allow(dead_code)] HANDLE);

impl SingleInstance {
    /// `None` when another instance already owns `name`.
    pub fn acquire(name: &str) -> Option<Self> {
        let name = wide(name);
        unsafe {
            let handle = CreateMutexW(None, true, PCWSTR(name.as_ptr())).ok()?;
            (GetLastError() != ERROR_ALREADY_EXISTS).then_some(Self(handle))
        }
    }
}

/// Time since the last keyboard or mouse input anywhere in the session. Never sees gamepads.
pub fn idle_time() -> Duration {
    let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if !GetLastInputInfo(&mut info).as_bool() {
            return Duration::ZERO;
        }
        // Both are 32-bit tick counts that wrap after 49.7 days.
        Duration::from_millis(GetTickCount().wrapping_sub(info.dwTime) as u64)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub plugged_in: bool,
}

/// The PC's own battery, or `None` on a desktop.
pub fn battery() -> Option<Battery> {
    const NO_SYSTEM_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    (status.BatteryFlag != NO_SYSTEM_BATTERY && status.BatteryLifePercent != UNKNOWN).then_some(Battery {
        percent: status.BatteryLifePercent,
        plugged_in: status.ACLineStatus == 1,
    })
}

/// (total, free) bytes of the drive holding `root`.
pub fn disk_space(root: &str) -> Option<(u64, u64)> {
    let root = wide(root);
    let (mut free, mut total) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), Some(&mut free), Some(&mut total), None) }.ok()?;
    Some((total, free))
}

/// Hands unused pages back to Windows, for when the launcher sits hidden behind a game.
pub fn trim_working_set() {
    unsafe {
        let _ = EmptyWorkingSet(GetCurrentProcess());
    }
}
