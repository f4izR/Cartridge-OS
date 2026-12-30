use egui::Color32;

pub const DEFAULT_ACCENT1: &str = "#51E7ED";
pub const DEFAULT_ACCENT2: &str = "#168DDC";

pub const PRESETS: [(&str, &str, &str); 6] = [
    ("Default Cyan", DEFAULT_ACCENT1, DEFAULT_ACCENT2),
    ("Violet", "#B389F9", "#6C3CE9"),
    ("Crimson", "#FF6B81", "#C81E4A"),
    ("Emerald", "#52E7A6", "#0E9C64"),
    ("Amber", "#FFC857", "#E8871E"),
    ("Magenta", "#FF7AC6", "#D6248C"),
];

pub const BACKGROUND: Color32 = Color32::from_rgb(0x0D, 0x10, 0x16);
pub const SURFACE: Color32 = Color32::from_rgb(0x14, 0x17, 0x1D);
pub const RAISED: Color32 = Color32::from_rgb(0x1B, 0x20, 0x28);
pub const HOVER: Color32 = Color32::from_rgb(0x24, 0x2B, 0x35);
pub const BORDER: Color32 = Color32::from_rgb(0x30, 0x39, 0x46);
pub const TEXT: Color32 = Color32::from_rgb(0xFB, 0xFB, 0xFB);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xBC, 0xC1, 0xC9);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x76, 0x7D, 0x88);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x07, 0x10, 0x14);
pub const SUCCESS: Color32 = Color32::from_rgb(0x45, 0xD6, 0x9A);
pub const ERROR: Color32 = Color32::from_rgb(0xF0, 0x5D, 0x68);
pub const INFORMATION: Color32 = Color32::from_rgb(0x49, 0xC1, 0xED);
/// The pale blue used for text over artwork.
pub const ICE: Color32 = Color32::from_rgb(0xD7, 0xE9, 0xFF);

/// The accent colours and everything derived from them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// Primary accent: focus rings, buttons, icons.
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    /// Second gradient stop.
    pub deep: Color32,
    /// Halfway between the two: selection borders in grids.
    pub mid: Color32,
    /// Darkened pair behind the "Continue playing" card.
    pub hero: (Color32, Color32),
}

impl Theme {
    /// Anything that isn't a colour falls back to the default accent.
    pub fn new(accent1: &str, accent2: &str) -> Self {
        let accent = parse_hex(accent1).or_else(|| parse_hex(DEFAULT_ACCENT1)).unwrap_or(Color32::WHITE);
        let deep = parse_hex(accent2).or_else(|| parse_hex(DEFAULT_ACCENT2)).unwrap_or(Color32::WHITE);
        Self {
            accent,
            accent_hover: mix(accent, Color32::WHITE, 0.2),
            accent_pressed: mix(accent, Color32::BLACK, 0.2),
            deep,
            mid: mix(accent, deep, 0.5),
            hero: (mix(accent, Color32::BLACK, 0.75), mix(deep, Color32::BLACK, 0.75)),
        }
    }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let channel = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    Color32::from_rgb(channel(a.r(), b.r()), channel(a.g(), b.g()), channel(a.b(), b.b()))
}

/// `#RRGGBB`, with or without the `#`.
pub fn parse_hex(text: &str) -> Option<Color32> {
    let digits = text.trim().trim_start_matches('#');
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    Some(Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8))
}

pub fn to_hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_derives() {
        assert_eq!(parse_hex("#51E7ED"), Some(Color32::from_rgb(0x51, 0xE7, 0xED)));
        assert_eq!(parse_hex("51e7ed").map(to_hex).as_deref(), Some("#51E7ED"));
        assert_eq!(parse_hex("#+1234F"), None);
        assert_eq!(parse_hex("red"), None);
        assert_eq!(Theme::new("garbage", ""), Theme::new(DEFAULT_ACCENT1, DEFAULT_ACCENT2));
        assert_eq!(Theme::new("#000000", "#646464").mid, Color32::from_rgb(50, 50, 50));
    }
}
