//! Simple icons, kept as small pictures of how opaque they are and tinted when drawn.

use egui::{Color32, ColorImage, Context, Painter, Rect, TextureHandle, TextureOptions, Vec2};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Play,
    Previous,
    Next,
    Minimize,
    ExitToDesktop,
    Power,
}

impl Icon {
    #[cfg(test)]
    const ALL: [Self; 6] = [Self::Play, Self::Previous, Self::Next, Self::Minimize, Self::ExitToDesktop, Self::Power];

    fn png(self) -> &'static [u8] {
        match self {
            Self::Play => include_bytes!("../../icons/play.png"),
            Self::Previous => include_bytes!("../../icons/previous.png"),
            Self::Next => include_bytes!("../../icons/next.png"),
            Self::Minimize => include_bytes!("../../icons/minimize.png"),
            Self::ExitToDesktop => include_bytes!("../../icons/exittodesktop.png"),
            Self::Power => include_bytes!("../../icons/power.png"),
        }
    }

    fn image(self) -> ColorImage {
        let opacity = image::load_from_memory(self.png()).map(|i| i.into_luma8()).unwrap_or_default();
        let pixels = opacity.pixels().map(|p| Color32::from_white_alpha(p.0[0])).collect();
        ColorImage::new([opacity.width() as usize, opacity.height() as usize], pixels)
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
    ctx.load_texture(format!("{icon:?}"), icon.image(), options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws_something() {
        for icon in Icon::ALL {
            assert!(icon.image().pixels.iter().filter(|p| p.a() > 200).count() > 30, "{icon:?}");
        }
    }
}
