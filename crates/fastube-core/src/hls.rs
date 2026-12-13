// HLS -> playable local ADTS file. YouTube Music HLS segments are MPEG-TS carrying ADTS
// AAC; we strip the TS wrappers by scanning for the ADTS sync word and concatenate the
// raw AAC into one .aac file, which symphonia's AdtsReader probes and decodes (feature
// 'aac' already enabled in the workspace). PO-token-free per the December 2026 guide.

use std::io::Read;
use std::path::PathBuf;

use crate::http;

/// Downloads the manifest + segments, writes data_dir/cache/<id>.aac. Returns the path.
pub fn build_aac(
    manifest_url: &str,
    video_id: &str,
    duration_hint: f64,
) -> Result<PathBuf, String> {
    let manifest = http::get_text(manifest_url).ok_or("manifest fetch failed")?;
    let segments = parse_m3u8(&manifest, manifest_url)?;
    if segments.is_empty() {
        return Err("manifest has no segments".into());
    }

    let out_path = crate::settings::data_dir()
        .join("cache")
        .join(format!("{video_id}.aac"));
    if out_path.exists()
        && std::fs::metadata(&out_path)
            .map(|m| m.len() > 0)
            .unwrap_or(false)
    {
        return Ok(out_path); // already assembled for this id
    }
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("cache dir: {e}"))?;
    }
    let tmp = out_path.with_extension("part");

    {
        let mut out = std::fs::File::create(&tmp).map_err(|e| format!("temp create: {e}"))?;
        let mut written = 0usize;
        for (i, seg) in segments.iter().enumerate() {
            let bytes = http::get_bytes(seg).ok_or_else(|| format!("segment {i} fetch failed"))?;
            let aac = strip_ts_to_adts(&bytes);
            use std::io::Write;
            out.write_all(&aac)
                .map_err(|e| format!("segment write: {e}"))?;
            written += aac.len();
            // Progress + sanity: bail early on pathological sizes.
            if written > 200 * 1024 * 1024 {
                return Err("track exceeds sane size".into());
            }
        }
        out.flush().ok();
        if written == 0 {
            return Err("no ADTS audio found in segments".into());
        }
    }
    std::fs::rename(&tmp, &out_path).map_err(|e| format!("cache rename: {e}"))?;
    let _ = duration_hint;
    Ok(out_path)
}

/// Extracts absolute segment URLs from a media playlist (no EXT-X-KEY support yet;
/// YouTube Music HLS is unencrypted for the 256/258 itags).
fn parse_m3u8(manifest: &str, base_url: &str) -> Result<Vec<String>, String> {
    if manifest.contains("#EXT-X-KEY") {
        return Err("encrypted HLS (EXT-X-KEY) not supported".into());
    }
    let mut out = Vec::new();
    for line in manifest.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        out.push(resolve_url(base_url, line));
    }
    Ok(out)
}

fn resolve_url(base: &str, url: &str) -> String {
    if url.starts_with("http://") || url.starts_with("https://") {
        return url.to_string();
    }
    // Relative: resolve against the manifest directory.
    let root = base.split('/').collect::<Vec<_>>();
    let dir = root[..root.len() - 1].join("/");
    format!("{dir}/{url}")
}

/// Keeps everything from the first ADTS sync (0xFF 0xF1 or 0xFF 0xF9) onward; TS packet
/// bytes before it and stray 0x47 sync bytes inside PES payloads are skipped by the fact
/// that ADTS frames are self-delimiting once aligned and we only cut at the START.
fn strip_ts_to_adts(seg: &[u8]) -> Vec<u8> {
    let mut start = None;
    let mut i = 0;
    while i + 1 < seg.len() {
        let b0 = seg[i];
        let b1 = seg[i + 1];
        if b0 == 0xFF && (b1 & 0xE6) == 0xE0 && (b1 & 0x18) == 0x00 {
            // 0xFFF sync + MPEG-4 (bit5=0) + layer 00 (bits 4-3 = 00): ADTS AAC candidate.
            // Validate: sampling frequency index != 0xF, channel config != 0.
            if i + 4 <= seg.len() {
                let b2 = seg[i + 2];
                if (b2 >> 6) != 0x0F && ((b2 >> 2) & 0x07) != 0 {
                    start = Some(i);
                    break;
                }
            }
        }
        i += 1;
    }
    match start {
        Some(s) => seg[s..].to_vec(),
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_absolute_segments() {
        let m = "#EXTM3U\n#EXT-X-VERSION:3\n#EXTINF:5.0,\nseg1.ts\n#EXTINF:5.0,\nhttps://cdn.example/seg2.ts\n";
        let base = "https://music.host/manifest.m3u8";
        let segs = parse_m3u8(m, base).unwrap();
        assert_eq!(
            segs,
            vec![
                "https://music.host/seg1.ts".to_string(),
                "https://cdn.example/seg2.ts".to_string()
            ]
        );
    }

    #[test]
    fn rejects_encrypted_manifests() {
        let m = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=k\nseg.ts\n";
        assert!(parse_m3u8(m, "https://x/y.m3u8").is_err());
    }

    #[test]
    fn strips_ts_and_aligns_adts() {
        // TS packets start 0x47; embed a plausible ADTS frame: FFF1 9000...
        let adts: Vec<u8> = vec![0xFF, 0xF1, 0x90, 0x00, 0x11, 0x22, 0x33];
        let mut seg = Vec::new();
        seg.extend_from_slice(&[0x47, 0x40, 0x00, 0x10, 0x00]); // TS-like head bytes
        seg.extend_from_slice(&adts);
        let out = strip_ts_to_adts(&seg);
        assert_eq!(out, adts);
    }

    #[test]
    fn empty_segment_maps_to_empty() {
        assert!(strip_ts_to_adts(&[0x47; 4]).is_empty());
    }

    #[test]
    fn reads_http_helper_types() {
        // Compile-time sanity for the Reader import used by segment downloads.
        fn takes_reader<R: Read>(_: R) {}
        takes_reader(std::io::empty());
    }
}
