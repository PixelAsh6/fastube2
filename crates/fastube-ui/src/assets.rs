// Embedded assets: icons, logo, fonts. See assets/ (OFL fonts, ISC-derived icons).

use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

pub struct Assets;

macro_rules! files {
    ($($name:literal => $path:literal),* $(,)?) => {
        &[ $( ($name, include_bytes!(concat!("../assets/", $path))) ),* ]
    };
}

const FILES: &[(&str, &[u8])] = files! {
    "logo.svg" => "logo.svg",
    "icons/menu.svg" => "icons/menu.svg",
    "icons/home.svg" => "icons/home.svg",
    "icons/compass.svg" => "icons/compass.svg",
    "icons/library.svg" => "icons/library.svg",
    "icons/search.svg" => "icons/search.svg",
    "icons/chev-left.svg" => "icons/chev-left.svg",
    "icons/chev-right.svg" => "icons/chev-right.svg",
    "icons/refresh.svg" => "icons/refresh.svg",
    "icons/play.svg" => "icons/play.svg",
    "icons/pause.svg" => "icons/pause.svg",
    "icons/skip-back.svg" => "icons/skip-back.svg",
    "icons/skip-fwd.svg" => "icons/skip-fwd.svg",
    "icons/shuffle.svg" => "icons/shuffle.svg",
    "icons/repeat.svg" => "icons/repeat.svg",
    "icons/repeat-1.svg" => "icons/repeat-1.svg",
    "icons/trash-2.svg" => "icons/trash-2.svg",
    "icons/check.svg" => "icons/check.svg",
    "icons/gear.svg" => "icons/gear.svg",
    "icons/keyboard.svg" => "icons/keyboard.svg",
    "icons/wrench.svg" => "icons/wrench.svg",
    "icons/info.svg" => "icons/info.svg",
    "icons/list-plus.svg" => "icons/list-plus.svg",
    "icons/more.svg" => "icons/more.svg",
    "icons/volume-2.svg" => "icons/volume-2.svg",
    "icons/volume-x.svg" => "icons/volume-x.svg",
    "icons/devices.svg" => "icons/devices.svg",
    "icons/mic.svg" => "icons/mic.svg",
    "icons/queue.svg" => "icons/queue.svg",
    "icons/fullscreen.svg" => "icons/fullscreen.svg",
    "icons/user.svg" => "icons/user.svg",
    "icons/x.svg" => "icons/x.svg",
    "icons/clock.svg" => "icons/clock.svg",
    "icons/grip.svg" => "icons/grip.svg",
    "icons/download.svg" => "icons/download.svg",
    "icons/users.svg" => "icons/users.svg",
    "icons/smartphone.svg" => "icons/smartphone.svg",
    "icons/tv.svg" => "icons/tv.svg",
    "icons/sun.svg" => "icons/sun.svg",
    "icons/moon.svg" => "icons/moon.svg",
    "icons/minus.svg" => "icons/minus.svg",
    "icons/square.svg" => "icons/square.svg",
    "icons/qr.svg" => "icons/qr.svg",
    "icons/tri-down.svg" => "icons/tri-down.svg",
    "icons/fastube-glyph.svg" => "icons/fastube-glyph.svg",
    "fonts/Figtree-600.ttf" => "fonts/Figtree-600.ttf",
    "fonts/Figtree-700.ttf" => "fonts/Figtree-700.ttf",
    "fonts/Inter-Regular.ttf" => "fonts/Inter-Regular.ttf",
    "fonts/Inter-Medium.ttf" => "fonts/Inter-Medium.ttf",
    "fonts/Inter-SemiBold.ttf" => "fonts/Inter-SemiBold.ttf",
    "fonts/Inter-Bold.ttf" => "fonts/Inter-Bold.ttf",
};

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(FILES
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(FILES
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(name.to_string()))
            .collect())
    }
}

pub fn icon(name: &str) -> SharedString {
    SharedString::from(format!("icons/{name}.svg"))
}

pub const FONT_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Figtree-600.ttf");
pub const FONT_BOLD: &[u8] = include_bytes!("../assets/fonts/Figtree-700.ttf");

// Inter: the body font (OFL, bundled per the ytm-rs parity decision).
pub const INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
pub const INTER_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");
pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
pub const INTER_BOLD: &[u8] = include_bytes!("../assets/fonts/Inter-Bold.ttf");
