use cartridge_core::winutil::wide;
use egui::{Color32, ColorImage};
use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL, HICON};

const SIZE: i32 = 32;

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
}
