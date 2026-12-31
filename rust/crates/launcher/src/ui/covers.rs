//! Small pictures from the web for lists: album covers, avatars, server icons.

use crate::model::Model;
use crate::services::spotify::fetch_cover;
use egui::{Context, TextureHandle, TextureId, TextureOptions};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// By address. `None` until downloaded, and for good if that fails.
#[derive(Default)]
pub struct Covers(Arc<Mutex<HashMap<String, Option<TextureHandle>>>>);

impl Covers {
    /// Asks for the picture the first time.
    pub fn get(&self, ctx: &Context, model: &Model, url: &str) -> Option<TextureId> {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(texture) = known.get(url) {
            return texture.as_ref().map(TextureHandle::id);
        }
        known.insert(url.to_owned(), None);
        let (covers, ctx, ui, url) = (self.0.clone(), ctx.clone(), model.ui.clone(), url.to_owned());
        model.decoding.run(move || {
            let Some(image) = fetch_cover(&url) else { return };
            let texture = ctx.load_texture("cover", image, TextureOptions::LINEAR);
            covers.lock().unwrap_or_else(PoisonError::into_inner).insert(url, Some(texture));
            ui.post(|_| {}); // draws a new frame
        });
        None
    }
}
