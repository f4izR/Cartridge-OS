use super::process::Process;
use cartridge_core::winutil::wide;
use std::path::Path;
use windows::core::{w, PCWSTR};
use windows::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWMINIMIZED, SW_SHOWNORMAL};

/// `steam://…` and `shell:appsFolder\…` are targets for the shell, not paths.
pub fn is_shell_target(target: &str) -> bool {
    target.contains("://") || target.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("shell:"))
}

/// Opens an exe, URL or shell target. Exes start in their own folder, since many games find their data
/// through relative paths. `Ok(None)` when the shell passed the request to something already running.
pub fn open(target: &str, args: Option<&str>, minimized: bool) -> windows::core::Result<Option<Process>> {
    let directory = if is_shell_target(target) {
        String::new()
    } else {
        Path::new(target).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default()
    };
    let (file, args, directory) = (wide(target), args.map(wide), wide(&directory));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: args.as_ref().map_or(PCWSTR::null(), |a| PCWSTR(a.as_ptr())),
        lpDirectory: if directory.len() > 1 { PCWSTR(directory.as_ptr()) } else { PCWSTR::null() },
        nShow: if minimized { SW_SHOWMINIMIZED.0 } else { SW_SHOWNORMAL.0 },
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }?;
    Ok(Process::from_handle(info.hProcess))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_targets_from_paths() {
        assert!(is_shell_target("steam://rungameid/10"));
        assert!(is_shell_target(r"shell:appsFolder\Foo!App"));
        assert!(!is_shell_target(r"C:\Games\a.exe"));
        assert!(!is_shell_target("é"));
    }

    #[test]
    fn a_missing_exe_is_an_error() {
        assert!(open(r"C:\no-such-dir\no-such-game.exe", None, false).is_err());
    }
}
