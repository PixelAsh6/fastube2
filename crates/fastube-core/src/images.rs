// Cover art URLs + fetch. Priority: the response's own thumbnail arrays (exact URLs),
// fallback to the i.ytimg.com patterns. Disk cache keyed by sha256 of the URL.

use std::path::PathBuf;

use sha2::{Digest, Sha256};

use crate::http;

/// Best-first cover URL candidates for a video, from the player response when available.
pub fn cover_candidates(video_id: &str, player: &serde_json::Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(thumbs) = player
        .pointer("/videoDetails/thumbnails")
        .and_then(|t| t.as_array())
    {
        for t in thumbs.iter().rev() {
            if let Some(u) = t.get("url").and_then(|u| u.as_str()) {
                out.push(expand(u));
            }
        }
    }
    if out.is_empty() {
        out.push(format!(
            "https://i.ytimg.com/vi/{video_id}/maxresdefault.jpg"
        ));
        out.push(format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"));
    }
    out
}

fn expand(url: &str) -> String {
    if url.starts_with("//") {
        format!("https:{url}")
    } else {
        url.to_string()
    }
}

/// Fetches (with disk cache) and returns image bytes; None = no art available.
pub fn fetch_cover(url: &str) -> Option<Vec<u8>> {
    let path = cache_path(url);
    if let Ok(bytes) = std::fs::read(&path) {
        if !bytes.is_empty() {
            return Some(bytes);
        }
    }
    let bytes = http::get_bytes(url)?;
    // i.ytimg.com 404s render as a tiny placeholder image; those are < 1 KB.
    if bytes.len() < 1024 {
        return None;
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    std::fs::write(&path, &bytes).ok();
    Some(bytes)
}

fn cache_path(url: &str) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    let hash = format!("{:x}", hasher.finalize());
    crate::settings::data_dir()
        .join("cache")
        .join("img")
        .join(format!("{hash}.img"))
}
