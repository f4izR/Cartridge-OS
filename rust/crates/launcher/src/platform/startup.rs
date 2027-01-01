//! Opening the launcher when the user signs in to Windows.
//!
//! The installer adds an entry for everyone on the PC, which only an administrator can remove. So turning
//! this off is a setting: Windows still runs the entry, and the launcher closes again at once. Turning it
//! on adds an entry for this user if there is no working one.

use cartridge_core::winutil::{registry_bytes, registry_string, remove_user_value, set_user_string, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use cartridge_core::{paths, AppSettings};

/// Tells the launcher that Windows started it.
pub const SIGN_IN: &str = "--sign-in";

const RUN: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
/// Where Task Manager and Windows Settings note which entries the user turned off.
const APPROVED: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

fn name() -> &'static str {
    if paths::is_trial_run() { "Cartridge OS Trial" } else { "Cartridge OS" }
}

/// An entry marked with an odd first byte has been turned off.
fn turned_off(mark: Option<Vec<u8>>) -> bool {
    mark.and_then(|m| m.first().copied()).is_some_and(|first| first % 2 == 1)
}

fn has_working_entry() -> bool {
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER]
        .into_iter()
        .any(|root| registry_string(root, RUN, name()).is_some() && !turned_off(registry_bytes(root, APPROVED, name())))
}

pub fn is_on(settings: &AppSettings) -> bool {
    settings.start_with_windows && has_working_entry()
}

/// The caller saves the settings.
pub fn set(settings: &mut AppSettings, on: bool) -> Result<(), String> {
    if !on {
        remove_user_value(RUN, name());
    } else if !has_working_entry() {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        remove_user_value(APPROVED, name());
        set_user_string(RUN, name(), &format!("\"{}\" {SIGN_IN}", exe.display())).map_err(|e| e.message())?;
    }
    settings.start_with_windows = on;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_on_and_off_for_this_user() {
        crate::test_data_dir(); // uses the trial name, never the real entry
        let mut settings = AppSettings::default();
        set(&mut settings, true).unwrap();
        assert!(is_on(&settings));
        assert!(registry_string(HKEY_CURRENT_USER, RUN, name()).unwrap().ends_with(SIGN_IN));
        set(&mut settings, false).unwrap();
        assert!(!is_on(&settings) && !has_working_entry());
    }

    #[test]
    fn reads_task_managers_mark() {
        assert!(turned_off(Some(vec![3, 0, 0, 0])));
        assert!(!turned_off(Some(vec![2, 0, 0, 0])));
        assert!(!turned_off(None));
    }
}
