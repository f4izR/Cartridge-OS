use egui::{FontData, FontDefinitions, FontFamily, FontId};
use std::os::windows::io::AsRawHandle;
use std::sync::{Arc, OnceLock};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Memory::{CreateFileMappingW, MapViewOfFile, FILE_MAP_READ, PAGE_READONLY};

const SEMIBOLD: &str = "semibold";
const BOLD: &str = "bold";
const LIGHT: &str = "light";
const ICONS: &str = "icons";

/// The fonts Windows already ships. egui's own font stays as the last resort.
pub fn definitions() -> FontDefinitions {
    static FONTS: OnceLock<FontDefinitions> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut fonts = FontDefinitions::default();
            let fallbacks = fonts.families[&FontFamily::Proportional].clone();
            let folder = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()) + r"\Fonts\";
            let mut load = |name: &str, file: &str| {
                if let Some(bytes) = map_file(&format!("{folder}{file}")) {
                    fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
                }
            };
            load("regular", "segoeui.ttf");
            load(SEMIBOLD, "seguisb.ttf");
            load(BOLD, "segoeuib.ttf");
            load(LIGHT, "segoeuil.ttf");
            load(ICONS, "segmdl2.ttf");
            load("symbols", "seguisym.ttf");
            load("emoji", "seguiemj.ttf");

            let loaded = fonts.font_data.clone();
            let mut family = |family: FontFamily, first: &str| {
                let names = [first, "regular", "symbols", "emoji"].into_iter().map(String::from);
                let mut list: Vec<String> = Vec::new();
                for name in names.chain(fallbacks.iter().cloned()) {
                    if loaded.contains_key(&name) && !list.contains(&name) {
                        list.push(name);
                    }
                }
                fonts.families.insert(family, list);
            };
            family(FontFamily::Proportional, "regular");
            for name in [SEMIBOLD, BOLD, LIGHT, ICONS] {
                family(FontFamily::Name(name.into()), name);
            }
            fonts
        })
        .clone()
}

/// The file as memory that Windows reads in when needed and shares with every other program using it. Fonts are
/// large, and egui would keep two copies of each otherwise. Stays for as long as the program runs.
fn map_file(path: &str) -> Option<&'static [u8]> {
    let file = std::fs::File::open(path).ok()?;
    let length = usize::try_from(file.metadata().ok()?.len()).ok().filter(|&l| l > 0)?;
    // SAFETY: the view is never unmapped, is as long as the file, and Windows doesn't let a mapped file shrink.
    unsafe {
        let mapping = CreateFileMappingW(HANDLE(file.as_raw_handle()), None, PAGE_READONLY, 0, 0, PCWSTR::null()).ok()?;
        let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
        let _ = CloseHandle(mapping); // the view keeps it alive
        (!view.Value.is_null()).then(|| std::slice::from_raw_parts(view.Value as *const u8, length))
    }
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn semibold(size: f32) -> FontId {
    named(SEMIBOLD, size)
}
pub fn bold(size: f32) -> FontId {
    named(BOLD, size)
}
pub fn light(size: f32) -> FontId {
    named(LIGHT, size)
}
/// Segoe MDL2 Assets.
pub fn icon(size: f32) -> FontId {
    named(ICONS, size)
}

fn named(name: &'static str, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(name.into()))
}
