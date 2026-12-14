// Cover art: embedded (m4a covr) for local files, URL-keyed for streamed tracks. Decoded
// once to a GPUI RenderImage and cached (negatives cached too - artless files stay cheap).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use gpui::{ImageSource, RenderImage};

#[derive(Default)]
pub struct ArtCache {
    map: Mutex<HashMap<String, Option<Arc<RenderImage>>>>,
}

impl ArtCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Embedded cover for a track file, extracted + decoded on first ask.
    pub fn get(&self, path: &Path) -> Option<Arc<RenderImage>> {
        let key = path.to_string_lossy().into_owned();
        if let Some(hit) = self.map.lock().expect("art cache mutex").get(&key) {
            return hit.clone();
        }
        let decoded = fastube_audio::extract_cover(path)
            .and_then(|b| decode_bytes(&b))
            .map(Arc::new);
        self.map
            .lock()
            .expect("art cache mutex")
            .insert(key, decoded.clone());
        decoded
    }

    /// Art from a remote URL: bytes are fetched by the caller (off the UI thread) and
    /// passed in; we decode + cache by URL.
    pub fn store_url_bytes(&self, url: &str, bytes: &[u8]) -> Option<Arc<RenderImage>> {
        let decoded = decode_bytes(bytes).map(Arc::new);
        self.map
            .lock()
            .expect("art cache mutex")
            .insert(url.to_string(), decoded.clone());
        decoded
    }

    pub fn get_by_key(&self, key: &str) -> Option<Arc<RenderImage>> {
        self.map
            .lock()
            .expect("art cache mutex")
            .get(key)
            .cloned()
            .flatten()
    }
}

fn decode_bytes(bytes: &[u8]) -> Option<RenderImage> {
    let img = image::load_from_memory(bytes).ok()?;
    // gpui's Windows renderer expects BGRA byte order (its own decoders swap R/B before
    // handing frames over, see gpui-pre platform.rs decode_static_image). Feeding plain
    // RGBA here renders red and blue swapped: covers and photos come out "inversed".
    let mut data = img.to_rgba8();
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(RenderImage::new(vec![image::Frame::new(data)]))
}

/// Convenience for element building: an ImageSource over the cached art.
pub fn source(art: Arc<RenderImage>) -> ImageSource {
    ImageSource::Render(art)
}
