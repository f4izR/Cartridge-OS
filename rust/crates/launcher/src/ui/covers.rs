//! Pictures from the web: album covers, avatars, screenshots.

use crate::model::Model;
use crate::services::artwork_cache;
use cartridge_core::artwork::http_agent;
use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions, Vec2};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Duration;
use ureq::Agent;

/// Side of the small square ones in lists.
pub const SQUARE: u32 = 112;
const MAX_BYTES: u64 = 16 * 1024 * 1024;

static HTTP: LazyLock<Agent> = LazyLock::new(|| http_agent(Duration::from_secs(20)));

/// By address and width. `None` until downloaded, and for good if that fails. They go with the page or panel
/// that shows them.
#[derive(Default, Clone)]
pub struct Covers(Arc<Mutex<HashMap<(String, u32), Option<TextureHandle>>>>);

impl Covers {
    /// A small square one. Asks for the picture the first time.
    pub fn get(&self, ctx: &Context, model: &Model, url: &str) -> Option<TextureId> {
        self.load(ctx, model, url, SQUARE, true).map(|t| t.id())
    }

    /// In its own shape, at most `width` pixels wide, with its size.
    pub fn wide(&self, ctx: &Context, model: &Model, url: &str, width: u32) -> Option<(TextureId, Vec2)> {
        self.load(ctx, model, url, width, false).map(|t| (t.id(), t.size_vec2()))
    }

    fn load(&self, ctx: &Context, model: &Model, url: &str, width: u32, square: bool) -> Option<TextureHandle> {
        let key = (url.to_owned(), width);
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(texture) = known.get(&key) {
            return texture.clone();
        }
        known.insert(key.clone(), None);
        let (covers, ctx, ui) = (Arc::downgrade(&self.0), ctx.clone(), model.ui.clone());
        model.background(move || {
            // Whoever wanted it may be gone by now.
            if covers.strong_count() == 0 {
                return;
            }
            let Some(image) = fetch(&key.0, width, square) else { return };
            let Some(covers) = covers.upgrade() else { return };
            let options = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
            let texture = ctx.load_texture("picture", image, options);
            covers.lock().unwrap_or_else(PoisonError::into_inner).insert(key, Some(texture));
            ui.post(|_| {}); // draws a new frame
        });
        None
    }
}

fn fetch(url: &str, width: u32, square: bool) -> Option<ColorImage> {
    if !url.starts_with("https://") {
        return None;
    }
    let mut response = HTTP.get(url).call().ok().filter(|r| r.status().is_success())?;
    let bytes = response.body_mut().with_config().limit(MAX_BYTES).read_to_vec().ok()?;
    if square { artwork_cache::square(&bytes, width) } else { artwork_cache::shrink(&bytes, width) }
}
