use cartridge_core::winutil::wide;
use egui::{Color32, ColorImage};
use std::ffi::c_void;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::SIZE as Size;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDIBits, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SIGDN_NORMALDISPLAY, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL, HICON};

const SIZE: i32 = 32;
const LARGE: i32 = 64;

/// The icon Explorer shows for an exe. The calling thread needs COM.
pub fn extract(exe_path: &str) -> Option<ColorImage> {
    if !std::path::Path::new(exe_path).is_file() {
        return None;
    }
    let path = wide(exe_path);
    let mut info = SHFILEINFOW::default();
    unsafe {
        SHGetFileInfoW(
            PCWSTR(path.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if info.hIcon.is_invalid() {
            return None;
        }
        let image = render(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        image
    }
}

/// An installed app, by the ID Windows knows it by. The calling thread needs COM.
fn shell_item(app: &str) -> Option<IShellItem> {
    if app.is_empty() {
        return None;
    }
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(format!(r"shell:AppsFolder\{app}")), None) }.ok()
}

/// Its name in the Start menu.
pub fn app_name(app: &str) -> Option<String> {
    unsafe {
        let name = shell_item(app)?.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let text = name.to_string().ok().filter(|t| !t.is_empty());
        CoTaskMemFree(Some(name.0 as *const c_void));
        text
    }
}

/// The icon of a playing app, which reports either an exe or such an ID.
pub fn for_app(app: &str) -> Option<ColorImage> {
    extract(app).or_else(|| unsafe {
        use windows::core::Interface;
        let factory: IShellItemImageFactory = shell_item(app)?.cast().ok()?;
        let bitmap = factory.GetImage(Size { cx: LARGE, cy: LARGE }, SIIGBF_ICONONLY).ok()?;
        let image = pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        image
    })
}

unsafe fn pixels(bitmap: HBITMAP) -> Option<ColorImage> {
    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: LARGE,
            biHeight: -LARGE, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bgra = vec![0u8; (LARGE * LARGE * 4) as usize];
    let dc = CreateCompatibleDC(None);
    let lines = GetDIBits(dc, bitmap, 0, LARGE as u32, Some(bgra.as_mut_ptr().cast()), &mut header, DIB_RGB_COLORS);
    let _ = DeleteDC(dc);
    let image = bgra.chunks_exact(4).map(|p| Color32::from_rgba_premultiplied(p[2], p[1], p[0], p[3])).collect();
    (lines == LARGE).then(|| ColorImage::new([LARGE as usize; 2], image))
}

unsafe fn render(icon: HICON) -> Option<ColorImage> {
    let header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE,
            biHeight: -SIZE, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let dc = CreateCompatibleDC(None);
    let mut bits: *mut c_void = std::ptr::null_mut();
    let Ok(bitmap) = CreateDIBSection(Some(dc), &header, DIB_RGB_COLORS, &mut bits, None, 0) else {
        let _ = DeleteDC(dc);
        return None;
    };
    let previous = SelectObject(dc, bitmap.into());
    let drawn = DrawIconEx(dc, 0, 0, icon, SIZE, SIZE, 0, None, DI_NORMAL).is_ok();
    let _ = GdiFlush();
    let image = drawn.then(|| {
        let bgra = std::slice::from_raw_parts(bits as *const u8, (SIZE * SIZE * 4) as usize);
        // Icons without an alpha channel leave alpha at zero everywhere.
        let has_alpha = bgra.chunks_exact(4).any(|p| p[3] != 0);
        let pixels = bgra
            .chunks_exact(4)
            .map(|p| {
                let alpha = if has_alpha { p[3] } else if p[..3] == [0, 0, 0] { 0 } else { 255 };
                Color32::from_rgba_premultiplied(p[2], p[1], p[0], alpha)
            })
            .collect();
        ColorImage::new([SIZE as usize; 2], pixels)
    });
    SelectObject(dc, previous);
    let _ = DeleteObject(bitmap.into());
    let _ = DeleteDC(dc);
    image
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_a_real_icon() {
        let image = super::extract(r"C:\Windows\explorer.exe").unwrap();
        assert!(image.pixels.iter().any(|p| p.a() > 0));
        assert!(super::extract(r"C:\nope.exe").is_none());
    }

    #[test]
    fn knows_installed_apps() {
        unsafe {
            let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
        }
        // Part of every Windows, under a fixed ID.
        let app = "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
        assert!(super::app_name(app).is_some_and(|name| !name.contains('!')));
        assert!(super::for_app(app).unwrap().pixels.iter().any(|p| p.a() > 0));
        assert!(super::app_name("no.such.app").is_none() && super::for_app("no.such.app").is_none());
    }
}
