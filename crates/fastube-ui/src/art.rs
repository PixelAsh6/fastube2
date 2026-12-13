// Embedded cover art: extract from local files (m4a covr atom) and decode to GPUI
// RenderImages, cached per path (negatives cached too - files without art stay cheap).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui::{ImageSource, RenderImage};

#[derive(Default)]
pub struct ArtCache {
    map: Mutex<HashMap<PathBuf, Option<Arc<RenderImage>>>>,
}

impl ArtCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns art for a track file, extracting + decoding on first ask. Files with no
    /// embedded cover cache a None (re-checked only if asked with `force`).
    pub fn get(&self, path: &Path) -> Option<Arc<RenderImage>> {
        self.get_inner(path, false)
    }

    pub fn get_or_reload(&self, path: &Path) -> Option<Arc<RenderImage>> {
        self.get_inner(path, true)
    }

    fn get_inner(&self, path: &Path, force: bool) -> Option<Arc<RenderImage>> {
        let mut map = self.map.lock().expect("art cache mutex");
        if !force {
            if let Some(hit) = map.get(path) {
                return hit.clone();
            }
        }
        let decoded = decode_file(path).map(Arc::new);
        map.insert(path.to_path_buf(), decoded.clone());
        decoded
    }
}

fn decode_file(path: &Path) -> Option<RenderImage> {
    let bytes = fastube_audio::extract_cover(path)?;
    let img = image::load_from_memory(&bytes).ok()?;
    let frame = image::Frame::new(img.to_rgba8());
    Some(RenderImage::new(vec![frame]))
}

/// Convenience for element building: an ImageSource over the cached art.
pub fn source(art: Arc<RenderImage>) -> ImageSource {
    ImageSource::Render(art)
}
