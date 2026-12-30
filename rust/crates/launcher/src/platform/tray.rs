//! The tray icon and the Ctrl+Shift+O hotkey. Both live on one hidden window with its own thread, so a
//! menu held open never stalls the UI and both keep working while no launcher window exists.

use cartridge_core::winutil::wide;
use std::sync::mpsc;
use std::sync::OnceLock;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_ERROR, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, NOTIFY_ICON_MESSAGE,
};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    Open,
    Exit,
    OverlayHotkey,
}

const WM_TRAY: u32 = WM_APP + 1;
const WM_BALLOON: u32 = WM_APP + 2;
const WM_QUIT_TRAY: u32 = WM_APP + 3;
const HOTKEY_ID: i32 = 1;
const ICON_ID: u32 = 1;
const MENU_OPEN: usize = 1;
const MENU_EXIT: usize = 2;

struct State {
    events: Box<dyn Fn(TrayEvent) + Send + Sync>,
    taskbar_created: u32,
}
static STATE: OnceLock<State> = OnceLock::new();

pub struct Tray {
    hwnd: isize,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Tray {
    /// Call once per process.
    pub fn start(events: impl Fn(TrayEvent) + Send + Sync + 'static) -> Self {
        let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let _ = STATE.set(State { events: Box::new(events), taskbar_created });
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::Builder::new().name("tray".into()).spawn(move || run(tx)).ok();
        Self { hwnd: rx.recv().unwrap_or(0), thread }
    }

    pub fn balloon(&self, title: &str, text: &str) {
        let message = Box::into_raw(Box::new((title.to_owned(), text.to_owned())));
        unsafe {
            if PostMessageW(Some(self.window()), WM_BALLOON, WPARAM(0), LPARAM(message as isize)).is_err() {
                drop(Box::from_raw(message));
            }
        }
    }

    fn window(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(Some(self.window()), WM_QUIT_TRAY, WPARAM(0), LPARAM(0));
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(ready: mpsc::Sender<isize>) {
    unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("CartridgeOS.Tray");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            lpszClassName: class,
            ..Default::default()
        });
        // An ordinary hidden window, not a message-only one: those never receive TaskbarCreated.
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW, class, w!("Cartridge OS"), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance.into()), None,
        ) else {
            let _ = ready.send(0);
            return;
        };
        notify(hwnd, NIM_ADD, None);
        // Fails if another app owns the combination. The tray and the controller button still work.
        let _ = RegisterHotKey(Some(hwnd), HOTKEY_ID, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, b'O' as u32);
        let _ = ready.send(hwnd.0 as isize);

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
        notify(hwnd, NIM_DELETE, None);
        let _ = DestroyWindow(hwnd);
    }
}

unsafe fn notify(hwnd: HWND, action: NOTIFY_ICON_MESSAGE, balloon: Option<(&str, &str)>) {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: app_icon(),
        ..Default::default()
    };
    copy_text(&mut data.szTip, "Cartridge OS");
    if let Some((title, text)) = balloon {
        data.uFlags |= NIF_INFO;
        data.dwInfoFlags = NIIF_ERROR;
        copy_text(&mut data.szInfoTitle, title);
        copy_text(&mut data.szInfo, text);
    }
    let _ = Shell_NotifyIconW(action, &data);
}

/// Resource 1 is the icon build.rs embeds.
unsafe fn app_icon() -> HICON {
    let instance = GetModuleHandleW(None).unwrap_or_default();
    LoadIconW(Some(instance.into()), PCWSTR(1 as *const u16))
        .or_else(|_| LoadIconW(None, IDI_APPLICATION))
        .unwrap_or_default()
}

fn copy_text(target: &mut [u16], text: &str) {
    let mut units: Vec<u16> = text.encode_utf16().take(target.len() - 1).collect();
    // Don't cut a surrogate pair in half.
    if units.last().is_some_and(|u| (0xD800..0xDC00).contains(u)) {
        units.pop();
    }
    target[..units.len()].copy_from_slice(&units);
    target[units.len()] = 0;
}

fn emit(event: TrayEvent) {
    if let Some(state) = STATE.get() {
        (state.events)(event);
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_TRAY => match lparam.0 as u32 {
            WM_LBUTTONDBLCLK => emit(TrayEvent::Open),
            WM_RBUTTONUP => show_menu(hwnd),
            _ => {}
        },
        WM_BALLOON => {
            let (title, text) = *Box::from_raw(lparam.0 as *mut (String, String));
            notify(hwnd, NIM_MODIFY, Some((&title, &text)));
        }
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_ID => emit(TrayEvent::OverlayHotkey),
        WM_QUIT_TRAY => PostQuitMessage(0),
        // Explorer restarted and forgot every icon.
        _ if STATE.get().is_some_and(|s| s.taskbar_created == message) => notify(hwnd, NIM_ADD, None),
        _ => return DefWindowProcW(hwnd, message, wparam, lparam),
    }
    LRESULT(0)
}

unsafe fn show_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let (open, exit) = (wide("Open Cartridge OS"), wide("Exit Cartridge OS"));
    let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN, PCWSTR(open.as_ptr()));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, MENU_EXIT, PCWSTR(exit.as_ptr()));
    let _ = SetMenuDefaultItem(menu, MENU_OPEN as u32, 0);
    let mut cursor = POINT::default();
    let _ = GetCursorPos(&mut cursor);
    // Without the foreground the menu would stay open when the user clicks elsewhere.
    let _ = SetForegroundWindow(hwnd);
    let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, cursor.x, cursor.y, None, hwnd, None);
    let _ = DestroyMenu(menu);
    match picked.0 as usize {
        MENU_OPEN => emit(TrayEvent::Open),
        MENU_EXIT => emit(TrayEvent::Exit),
        _ => {}
    }
}
