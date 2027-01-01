//! Resized copies of artwork, so a tile never decodes a 4K poster twice.

use cartridge_core::paths;
use egui::ColorImage;
use image::{imageops::FilterType, DynamicImage, ImageReader, RgbaImage};
use md5::{Digest, Md5};
use std::io;
use std::path::{Path, PathBuf};

/// JPEG takes a fraction of what PNG does for the same picture.
const CACHED: &str = "jpg";
const QUALITY: u8 = 92;
pub const TILE_WIDTH: u32 = 440;
pub const FULLSCREEN_WIDTH: u32 = 1920;

/// Decodes `path` no wider than `width`, through the disk cache when that saves work.
pub fn load(path: &Path, width: u32) -> Option<ColorImage> {
    load_rgba(path, width).map(to_color_image)
}

/// The smallest copy of `path` that still covers `width` x `height` without distortion, keeping
/// its aspect ratio. Never enlarged.
pub fn load_covering(path: &Path, width: u32, height: u32) -> Option<ColorImage> {
    let cached = paths::artwork_cache().join(format!("{}_{width}x{height}.{CACHED}", key(path)));
    load_cached(path, &cached, |w, h| {
        let scale = (width as f64 / w as f64).max(height as f64 / h as f64);
        (scale < 1.0).then(|| ((w as f64 * scale).ceil() as u32, (h as f64 * scale).ceil() as u32))
    })
    .map(to_color_image)
}

fn load_rgba(path: &Path, width: u32) -> Option<RgbaImage> {
    let cached = cached_path(path, width);
    load_cached(path, &cached, |w, h| {
        (w > width).then(|| (width, (h as u64 * width as u64 / w as u64).max(1) as u32))
    })
}

/// Decodes `path`, resizing to the size `wanted` asks for, and reuses or writes `cached`.
fn load_cached(path: &Path, cached: &Path, wanted: impl FnOnce(u32, u32) -> Option<(u32, u32)>) -> Option<RgbaImage> {
    if is_fresh(cached, path) {
        if let Some(image) = decode(cached) {
            return Some(image.into_rgba8());
        }
    }
    let image = decode(path)?;
    let Some((width, height)) = wanted(image.width(), image.height()) else {
        return Some(image.into_rgba8());
    };
    let small = image.resize_exact(width, height, FilterType::CatmullRom).into_rgba8();
    // JPEG has no transparency. The few pictures that do are resized each time.
    if small.pixels().all(|p| p.0[3] == 255) {
        let _ = save(&small, cached);
    }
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
    let file = io::BufWriter::new(std::fs::File::create(&temp)?);
    let rgb = DynamicImage::ImageRgba8(image.clone()).into_rgb8();
    image::codecs::jpeg::JpegEncoder::new_with_quality(file, QUALITY).encode_image(&rgb).map_err(io::Error::other)?;
    std::fs::rename(&temp, path)
}

pub fn decode(path: &Path) -> Option<DynamicImage> {
    // By content: downloads are often a different format from what their extension says.
    ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()
}

pub fn to_color_image(image: RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image.as_raw())
}

/// A heavily blurred copy: the soft colour backdrop behind a letterboxed picture, or for a portrait
/// cover filling the Home background. Blurring a small version and letting the GPU stretch it looks the
/// same as a sigma-40 blur at 1920 pixels.
pub fn load_blurred(path: &Path) -> Option<ColorImage> {
    let small = decode(path)?.thumbnail(320, 320).into_rgb8();
    let blurred = image::imageops::fast_blur(&small, 6.5);
    Some(to_color_image(DynamicImage::ImageRgb8(blurred).into_rgba8()))
}

fn key(path: &Path) -> String {
    Md5::digest(path.to_string_lossy().as_bytes()).iter().map(|b| format!("{b:02X}")).collect()
}

fn cached_path(path: &Path, width: u32) -> PathBuf {
    paths::artwork_cache().join(format!("{}_{width}.{CACHED}", key(path)))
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

pub fn custom_dir() -> PathBuf {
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

/// The middle of a downloaded picture as a square, no larger than `size`.
pub fn square(bytes: &[u8], size: u32) -> Option<ColorImage> {
    let image = image::load_from_memory(bytes).ok()?;
    let side = image.width().min(image.height());
    let square = image.crop_imm((image.width() - side) / 2, (image.height() - side) / 2, side, side);
    let square = if side > size { square.resize_exact(size, size, FilterType::CatmullRom) } else { square };
    Some(to_color_image(square.into_rgba8()))
}

/// Deletes resized copies of pictures no game uses any more, and those from when they were saved as PNG.
/// Everything else in the folder is left alone.
pub fn tidy(used: &[String]) {
    let keys: std::collections::HashSet<String> = used.iter().map(|path| key(path.as_ref())).collect();
    for entry in std::fs::read_dir(paths::artwork_cache()).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((made_from, size)) = name.split_once('_') else { continue };
        let is_ours = made_from.len() == 32
            && made_from.bytes().all(|b| b.is_ascii_hexdigit())
            && size.starts_with(|c: char| c.is_ascii_digit());
        let old = size.ends_with(".png") || size.ends_with(".tmp");
        if is_ours && (old || !keys.contains(made_from)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// At most `width` pixels wide, in its own shape.
pub fn shrink(bytes: &[u8], width: u32) -> Option<ColorImage> {
    let image = image::load_from_memory(bytes).ok()?;
    let image = if image.width() > width { image.resize(width, u32::MAX, FilterType::Triangle) } else { image };
    Some(to_color_image(image.into_rgba8()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Color32;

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
        let again = load(&source, 200).unwrap();
        let close = |a: Color32, b: Color32| a.to_array().into_iter().zip(b.to_array()).all(|(a, b)| a.abs_diff(b) <= 3);
        assert!(again.size == first.size && again.pixels.iter().zip(&first.pixels).all(|(a, b)| close(*a, *b)));
        assert_eq!(load(&source, 5000).unwrap().size, [800, 1200], "never enlarged");
        assert_eq!(load_covering(&source, 200, 200).unwrap().size, [200, 300]);
        assert_eq!(load_covering(&source, 5000, 100).unwrap().size, [800, 1200], "never enlarged");
        assert!(load_blurred(&source).unwrap().size[0] <= 320);

        // Tidying up keeps what is used, and everything that isn't a resized copy.
        let folder = paths::artwork_cache();
        let names = ["0123456789abcdef0123456789abcdef_440.jpg", "0123456789ABCDEF0123456789ABCDEF_9x9.png", "notes_1.txt", "my_picture.png"];
        names.iter().for_each(|name| std::fs::write(folder.join(name), "x").unwrap());
        let old = cached.with_extension("png");
        std::fs::write(&old, "x").unwrap();
        tidy(&[source.to_string_lossy().into_owned()]);
        assert!(cached.exists() && !old.exists());
        assert_eq!(names.map(|name| folder.join(name).exists()), [false, false, true, true]);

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
