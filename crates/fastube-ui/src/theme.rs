// Theme tokens (design/tokens.json is the source of truth) plus the accent engine.
// Colors are handled as 0xRRGGBBAA u32 values and converted with gpui::rgba();
// interpolation runs on the RGB channels.

use gpui::{Rgba, rgba};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Accent {
    Teal,
    Red,
    Purple,
    Gold,
}

pub const ACCENTS: [Accent; 4] = [Accent::Teal, Accent::Red, Accent::Purple, Accent::Gold];

pub fn pack(rgb: u32) -> Rgba {
    rgba((rgb << 8) | 0xFF)
}

pub fn parts(rgb: u32) -> [f32; 3] {
    [
        ((rgb >> 16) & 0xFF) as f32,
        ((rgb >> 8) & 0xFF) as f32,
        (rgb & 0xFF) as f32,
    ]
}

#[allow(dead_code)]
pub fn mix(from: u32, to: u32, t: f32) -> u32 {
    let a = parts(from);
    let b = parts(to);
    let t = t.clamp(0., 1.);
    let ch = |i: usize| (a[i] + (b[i] - a[i]) * t).round() as u32;
    (ch(0) << 16) | (ch(1) << 8) | ch(2)
}

/// Darkens a 0xRRGGBB color by a factor (1.0 = unchanged).
pub fn darken(rgb: u32, factor: f32) -> Rgba {
    let p = parts(rgb);
    let ch = |i: usize| (p[i] * factor).round() as u32;
    pack((ch(0) << 16) | (ch(1) << 8) | ch(2))
}

impl Accent {
    /// (a, b): the two art-sampled colors as 0xRRGGBB, a lighter, b darker.
    pub fn pair_rgb(self) -> (u32, u32) {
        match self {
            Accent::Teal => (0x45D8C8, 0x17455E),
            Accent::Red => (0xFF7A4D, 0x5E1A16),
            Accent::Purple => (0xA24DFF, 0x3B0F6B),
            Accent::Gold => (0xE8B84B, 0x4A3410),
        }
    }

    pub fn next(self) -> Self {
        let i = ACCENTS.iter().position(|a| *a == self).unwrap_or(0);
        ACCENTS[(i + 1) % ACCENTS.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            Accent::Teal => "teal",
            Accent::Red => "red",
            Accent::Purple => "purple",
            Accent::Gold => "gold",
        }
    }
}

/// Keeps gpui-kit's own global theme (its Inputs paint from it) on the right mode AND
/// the Inter body font: its default ".SystemUIFont" does not exist on Windows, so inputs
/// and pickers otherwise fall back to a serif face.
pub fn sync_kit(mode: ThemeMode, cx: &mut gpui::App) {
    gpui_kit::component::Theme::change(
        match mode {
            ThemeMode::Dark => gpui_kit::component::ThemeMode::Dark,
            ThemeMode::Light => gpui_kit::component::ThemeMode::Light,
        },
        None,
        cx,
    );
    gpui_kit::component::Theme::global_mut(cx).font_family = "Inter".into();
    // Input placeholders (search "Search songs, albums, artists") paint from the kit
    // theme's muted foreground: keep it readable at full weight, not washed out.
    gpui_kit::component::Theme::global_mut(cx).muted_foreground = gpui::rgba(0xB9B2BFFF).into();
}

/// The active tokens for one frame. Built from mode + accent each render.
#[derive(Clone, Copy)]
pub struct Theme {
    pub mode: ThemeMode,
    /// The two art colors as 0xRRGGBB (already interpolated toward the target).
    pub accent_a_rgb: u32,
    pub accent_b_rgb: u32,
}

impl Theme {
    pub fn accent_a(self) -> Rgba {
        pack(self.accent_a_rgb)
    }
    pub fn bg(self) -> Rgba {
        match self.mode {
            ThemeMode::Dark => rgba(0x0C0A0EFF),
            ThemeMode::Light => rgba(0xFAF8FCFF),
        }
    }
    pub fn surface(self) -> Rgba {
        match self.mode {
            ThemeMode::Dark => rgba(0x16131AFF),
            ThemeMode::Light => rgba(0xFFFFFFFF),
        }
    }
    pub fn raised(self) -> Rgba {
        match self.mode {
            ThemeMode::Dark => rgba(0x211C26FF),
            ThemeMode::Light => rgba(0xF1EEF6FF),
        }
    }
    pub fn hover(self) -> Rgba {
        match self.mode {
            ThemeMode::Dark => rgba(0x2C2632FF),
            ThemeMode::Light => rgba(0xE9E4F0FF),
        }
    }
    pub fn line(self) -> Rgba {
        match self.mode {
            ThemeMode::Dark => rgba(0xFFFFFF14),
            ThemeMode::Light => rgba(0x140A1E1A),
        }
    }
    pub fn fg(self) -> Rgba {
        match self.mode {
            ThemeMode::Dark => rgba(0xF4F1F6FF),
            ThemeMode::Light => rgba(0x17131CFF),
        }
    }
    pub fn fg2(self) -> Rgba {
        match self.mode {
            ThemeMode::Dark => rgba(0xB9B2BFFF),
            ThemeMode::Light => rgba(0x4A4452FF),
        }
    }
    pub fn fg3(self) -> Rgba {
        match self.mode {
            ThemeMode::Dark => rgba(0x8A8390FF),
            ThemeMode::Light => rgba(0x7A7482FF),
        }
    }
    pub fn home_end(self) -> Rgba {
        match self.mode {
            ThemeMode::Dark => rgba(0x0B0A0CFF),
            ThemeMode::Light => rgba(0xECE7F3FF),
        }
    }
    /// Player bar background: accent b darkened for text contrast.
    pub fn bar(self) -> Rgba {
        darken(self.accent_b_rgb, 0.55)
    }
    /// Right panel fill: translucent over the page gradient (M5 uses it).
    #[allow(dead_code)]
    pub fn panel(self) -> Rgba {
        match self.mode {
            ThemeMode::Dark => rgba(0x16131A9E),
            ThemeMode::Light => rgba(0xFFFFFFB8),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_interpolates_channels() {
        assert_eq!(mix(0x000000, 0xFFFFFF, 0.0), 0x000000);
        assert_eq!(mix(0x000000, 0xFFFFFF, 1.0), 0xFFFFFF);
        let half = mix(0x000000, 0xFFFFFF, 0.5);
        assert!(((half >> 16) & 0xFF) as i32 - 128 < 2);
    }

    #[test]
    fn mix_clamps_out_of_range_t() {
        assert_eq!(mix(0x101010, 0x202020, -5.0), 0x101010);
        assert_eq!(mix(0x101010, 0x202020, 5.0), 0x202020);
    }

    #[test]
    fn darken_scales_channels() {
        assert_eq!(darken(0xFFFFFF, 0.5), pack(0x808080));
        assert_eq!(darken(0x808080, 1.0), pack(0x808080));
    }
}
