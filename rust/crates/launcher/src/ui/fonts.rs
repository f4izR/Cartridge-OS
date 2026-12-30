use egui::{FontData, FontDefinitions, FontFamily, FontId};
use std::sync::{Arc, OnceLock};

const SEMIBOLD: &str = "semibold";
const BOLD: &str = "bold";
const BLACK: &str = "black";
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
                if let Ok(bytes) = std::fs::read(format!("{folder}{file}")) {
                    fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
                }
            };
            load("regular", "segoeui.ttf");
            load(SEMIBOLD, "seguisb.ttf");
            load(BOLD, "segoeuib.ttf");
            load(BLACK, "seguibl.ttf");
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
            for name in [SEMIBOLD, BOLD, BLACK, LIGHT, ICONS] {
                family(FontFamily::Name(name.into()), name);
            }
            fonts
        })
        .clone()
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
pub fn black(size: f32) -> FontId {
    named(BLACK, size)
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
