//! Vector icons, rasterised once per window and tinted when drawn.

use egui::{Color32, ColorImage, Context, Painter, Rect, TextureHandle, TextureOptions, Vec2};
use resvg::{tiny_skia, usvg};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Play,
    Pause,
    Previous,
    Next,
    Minimize,
    ExitToDesktop,
    Power,
    DropDown,
}

impl Icon {
    #[cfg(test)]
    const ALL: [Self; 8] = [
        Self::Play,
        Self::Pause,
        Self::Previous,
        Self::Next,
        Self::Minimize,
        Self::ExitToDesktop,
        Self::Power,
        Self::DropDown,
    ];

    /// (width, height, path)
    fn data(self) -> (f32, f32, &'static str) {
        match self {
            Self::Play => (12.0, 14.0, "M0,0 L0,14 L12,7 Z"),
            Self::Pause => (12.0, 14.0, "M1,0 H4.5 V14 H1 Z M7.5,0 H11 V14 H7.5 Z"),
            Self::Previous => (12.0, 12.0, "M0,0 H2 V12 H0 Z M12,0 V12 L3,6 Z"),
            Self::Next => (12.0, 12.0, "M10,0 H12 V12 H10 Z M0,0 L9,6 L0,12 Z"),
            Self::Minimize => (24.0, 24.0, "M6,19H18V21H6V19Z"),
            Self::ExitToDesktop => (24.0, 24.0, "M10.09,15.59L11.5,17L16.5,12L11.5,7L10.09,8.41L12.67,11H3V13H12.67L10.09,15.59M19,3H5C3.89,3 3,3.9 3,5V9H5V5H19V19H5V15H3V19C3,20.1 3.89,21 5,21H19C20.1,21 21,20.1 21,19V5C21,3.9 20.1,3 19,3Z"),
            Self::Power => (24.0, 24.0, "M13,3H11V13H13V3M17.83,5.17L16.41,6.58C17.99,7.86 19,9.81 19,12C19,15.87 15.87,19 12,19C8.13,19 5,15.87 5,12C5,9.81 6.01,7.86 7.58,6.58L6.17,5.17C4.23,6.82 3,9.26 3,12C3,16.97 7.03,21 12,21C16.97,21 21,16.97 21,12C21,9.26 19.77,6.82 17.83,5.17Z"),
            Self::DropDown => (8.0, 5.0, "M0,0 L8,0 L4,5 Z"),
        }
    }
}

#[derive(Default)]
pub struct Icons(HashMap<Icon, TextureHandle>);

impl Icons {
    /// Centred in `rect`, as large as fits.
    pub fn paint(&mut self, painter: &Painter, icon: Icon, rect: Rect, tint: Color32) {
        let texture = self.0.entry(icon).or_insert_with(|| load(painter.ctx(), icon));
        let size = texture.size_vec2();
        let fitted = size * (rect.width() / size.x).min(rect.height() / size.y);
        painter.image(
            texture.id(),
            Rect::from_center_size(rect.center(), fitted),
            Rect::from_min_size(Default::default(), Vec2::splat(1.0)),
            tint,
        );
    }
}

fn load(ctx: &Context, icon: Icon) -> TextureHandle {
    let options = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
    ctx.load_texture(format!("{icon:?}"), rasterise(icon, 64.0).unwrap_or(ColorImage::filled([1, 1], Color32::TRANSPARENT)), options)
}

fn rasterise(icon: Icon, size: f32) -> Option<ColorImage> {
    let (width, height, path) = icon.data();
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}"><path fill="#fff" d="{path}"/></svg>"##
    );
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).ok()?;
    let scale = size / width.max(height);
    let mut pixmap = tiny_skia::Pixmap::new((width * scale).ceil() as u32, (height * scale).ceil() as u32)?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    Some(ColorImage::from_rgba_premultiplied([pixmap.width() as usize, pixmap.height() as usize], pixmap.data()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws_something() {
        for icon in Icon::ALL {
            let image = rasterise(icon, 64.0).unwrap();
            assert!(image.pixels.iter().filter(|p| p.a() > 200).count() > 30, "{icon:?}");
        }
    }
}
