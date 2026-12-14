// Art-derived accent (M10 follow-through): extract a dominant vivid hue from cover
// bytes and build the (lighter, darker) accent pair the theme engine interpolates to.
// Grey/monochrome covers return None (keep the current accent).

/// Weighted dominant-hue extraction on a downscaled copy. Returns 0xRRGGBB pairs.
pub fn extract_accent(bytes: &[u8]) -> Option<(u32, u32)> {
    let img = image::load_from_memory(bytes).ok()?.to_rgb8();
    let small = image::imageops::resize(&img, 24, 24, image::imageops::FilterType::Triangle);

    // 12 hue bins; weight = saturation * value (vivid pixels dominate).
    let mut bins = [0f32; 12];
    let mut sums = [[0f32; 3]; 12]; // accumulated r,g,b means per bin
    let mut counts = [0u32; 12];
    for px in small.pixels() {
        let (r, g, b) = (
            px[0] as f32 / 255.0,
            px[1] as f32 / 255.0,
            px[2] as f32 / 255.0,
        );
        let max = r.max(g.max(b));
        let min = r.min(g.min(b));
        let v = max;
        let s = if max <= 0.0 { 0.0 } else { (max - min) / max };
        if v < 0.18 || v > 0.98 || s < 0.18 {
            continue; // near-black, blown-out white, or grey: no hue signal
        }
        let (h, s2, v2) = rgb_to_hsv(r, g, b);
        let bin = ((h * 12.0).floor() as usize).min(11);
        let weight = s2 * v2;
        bins[bin] += weight;
        sums[bin][0] += r * weight;
        sums[bin][1] += g * weight;
        sums[bin][2] += b * weight;
        counts[bin] += 1;
    }
    let best = (0..12).max_by(|a, b| bins[*a].total_cmp(&bins[*b]))?;
    if bins[best] <= 0.0 {
        return None;
    }
    let w = bins[best];
    let mean = [sums[best][0] / w, sums[best][1] / w, sums[best][2] / w];
    let (h, s, _) = rgb_to_hsv(mean[0], mean[1], mean[2]);
    let s = s.clamp(0.45, 0.85);
    let a = hsv_to_rgb(h, s, 0.62);
    let b = hsv_to_rgb(h, (s * 1.1).min(0.9), 0.22);
    Some((pack_rgb(a), pack_rgb(b)))
}

fn rgb_to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g.max(b));
    let min = r.min(g.min(b));
    let d = max - min;
    let h = if d <= 0.0 {
        0.0
    } else if max == r {
        (g - b) / d
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    let h = if h < 0.0 { h + 1.0 } else { h };
    (h, if max <= 0.0 { 0.0 } else { d / max }, max)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let i = (h * 6.0).floor() as i32 % 6;
    let f = h * 6.0 - (h * 6.0).floor();
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [r, g, b]
}

fn pack_rgb(c: [f32; 3]) -> u32 {
    let ch = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u32;
    (ch(c[0]) << 16) | (ch(c[1]) << 8) | ch(c[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(r: [u8; 3]) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        let img = image::RgbImage::from_fn(16, 16, |_, _| image::Rgb(r));
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut buf, image::ImageFormat::Png)
            .unwrap();
        buf.into_inner()
    }

    #[test]
    fn solid_red_yields_red_accent() {
        let (a, b) = extract_accent(&solid([200, 30, 30])).expect("red has a hue");
        let (ah, _, _) = rgb_to_hsv(
            ((a >> 16) & 0xFF) as f32 / 255.0,
            ((a >> 8) & 0xFF) as f32 / 255.0,
            (a & 0xFF) as f32 / 255.0,
        );
        // Red hue band (wrap-around around 0).
        assert!(ah < 0.15 || ah > 0.85, "hue {ah}");
        assert!(b < a || ((a >> 16) & 0xFF) > 100); // darker partner exists
    }

    #[test]
    fn grey_cover_returns_none() {
        assert_eq!(extract_accent(&solid([128, 128, 128])), None);
        assert_eq!(extract_accent(&solid([250, 250, 250])), None);
    }

    #[test]
    fn junk_bytes_return_none() {
        assert_eq!(extract_accent(b"not an image"), None);
    }
}
