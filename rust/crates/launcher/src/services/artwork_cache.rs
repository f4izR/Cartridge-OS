//! Resized copies of artwork, so a tile never decodes a 4K poster twice.

use cartridge_core::paths;
use egui::ColorImage;
use image::{imageops::FilterType, DynamicImage, ImageReader, RgbaImage};
use md5::{Digest, Md5};
use std::io;
use std::path::{Path, PathBuf};

pub const TILE_WIDTH: u32 = 300;
pub const FULLSCREEN_WIDTH: u32 = 1920;

/// Decodes `path` no wider than `width`, through the disk cache when that saves work.
pub fn load(path: &Path, width: u32) -> Option<ColorImage> {
    load_rgba(path, width).map(to_color_image)
}

fn load_rgba(path: &Path, width: u32) -> Option<RgbaImage> {
    let cached = cached_path(path, width);
    if is_fresh(&cached, path) {
        if let Some(image) = decode(&cached) {
            return Some(image.into_rgba8());
        }
    }
    let image = decode(path)?;
    if image.width() <= width {
        return Some(image.into_rgba8());
    }
    let height = (image.height() as u64 * width as u64 / image.width() as u64).max(1) as u32;
    let small = image.resize_exact(width, height, FilterType::CatmullRom).into_rgba8();
    let _ = save(&small, &cached);
    Some(small)
}

/// The cached copy is newer than the image it was made from.
fn is_fresh(cached: &Path, source: &Path) -> bool {
    let modified = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
    match (modified(cached), modified(source)) {
        (Some(cached), Some(source)) => cached >= source,
        _ => false,
    }
}

fn save(image: &RgbaImage, path: &Path) -> io::Result<()> {
    std::fs::create_dir_all(paths::artwork_cache())?;
    // Two threads may resize the same picture at once.
    let temp = path.with_extension(format!("{}.tmp", random_name()));
    image.save_with_format(&temp, image::ImageFormat::Png).map_err(io::Error::other)?;
    std::fs::rename(&temp, path)
}

pub fn decode(path: &Path) -> Option<DynamicImage> {
    // By content: downloads are often a different format from what their extension says.
    ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()
}

pub fn to_color_image(image: RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image.as_raw())
}

/// A heavily blurred copy to fill the space around a letterboxed picture. Blurring a small version and
/// letting the GPU stretch it looks the same as a sigma-40 blur at 1920 pixels.
pub fn load_blurred(path: &Path) -> Option<ColorImage> {
    let small = decode(path)?.thumbnail(320, 320).into_rgb8();
    let blurred = image::imageops::fast_blur(&small, 6.5);
    Some(to_color_image(DynamicImage::ImageRgb8(blurred).into_rgba8()))
}

fn key(path: &Path) -> String {
    Md5::digest(path.to_string_lossy().as_bytes()).iter().map(|b| format!("{b:02X}")).collect()
}

fn cached_path(path: &Path, width: u32) -> PathBuf {
    paths::artwork_cache().join(format!("{}_{width}.png", key(path)))
}

/// Deletes every resized copy of `path`, and `path` itself if it is a copy the app made.
pub fn purge(path: Option<&str>) {
    let Some(path) = path.map(Path::new) else { return };
    let prefix = format!("{}_", key(path));
    for entry in std::fs::read_dir(paths::artwork_cache()).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    if path.starts_with(custom_dir()) {
        let _ = std::fs::remove_file(path);
    }
}

fn custom_dir() -> PathBuf {
    paths::artwork_cache().join("custom")
}

fn random_name() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Copies a picked image into the app's own storage, so moving the original doesn't break the tile.
pub fn copy_into_storage(source: &Path) -> io::Result<PathBuf> {
    std::fs::create_dir_all(custom_dir())?;
    let extension = source.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "png".into());
    let target = custom_dir().join(format!("{}.{extension}", random_name()));
    std::fs::copy(source, &target)?;
    Ok(target)
}

/// Saves the given region of `source` to the app's own storage as a PNG.
pub fn save_crop(source: &DynamicImage, x: u32, y: u32, width: u32, height: u32) -> io::Result<PathBuf> {
    std::fs::create_dir_all(custom_dir())?;
    let target = custom_dir().join(format!("{}.png", random_name()));
    source.crop_imm(x, y, width, height).save(&target).map_err(io::Error::other)?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resizes_caches_and_purges() {
        let dir = tempfile::tempdir().unwrap();
        crate::test_data_dir();
        let source = dir.path().join("poster.jpg"); // PNG bytes under a wrong extension
        RgbaImage::from_pixel(800, 1200, image::Rgba([10, 200, 30, 255]))
            .save_with_format(&source, image::ImageFormat::Png)
            .unwrap();

        let first = load(&source, 200).unwrap();
        assert_eq!(first.size, [200, 300]);
        let cached = cached_path(&source, 200);
        assert!(cached.is_file());
        assert_eq!(load(&source, 200).unwrap().pixels, first.pixels);
        assert_eq!(load(&source, 5000).unwrap().size, [800, 1200], "never enlarged");
        assert!(load_blurred(&source).unwrap().size[0] <= 320);

        purge(source.to_str());
        assert!(!cached.exists());
        assert!(source.exists(), "the user's own file is never deleted");

        let copy = copy_into_storage(&source).unwrap();
        purge(copy.to_str());
        assert!(!copy.exists());

        std::fs::write(&source, "not an image").unwrap();
        assert!(load(&source, 200).is_none());
    }

    #[test]
    fn crops() {
        crate::test_data_dir();
        let image = DynamicImage::ImageRgba8(RgbaImage::from_fn(100, 60, |x, _| image::Rgba([x as u8, 0, 0, 255])));
        let path = save_crop(&image, 30, 0, 40, 60).unwrap();
        let cropped = decode(&path).unwrap().into_rgba8();
        assert_eq!(cropped.dimensions(), (40, 60));
        assert_eq!(cropped.get_pixel(0, 0)[0], 30);
        std::fs::remove_file(path).unwrap();
    }
}
