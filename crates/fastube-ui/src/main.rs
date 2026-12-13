// FasTUBE - fastube binary. M1: shell + theme engine over the wireframe fixtures.

mod appview;
mod assets;
mod pages;
mod palette_cmd;
mod state;
mod theme;
mod views;

use appview::{AppView, WINDOW_MIN, WINDOW_START, key_bindings};
use assets::Assets;
use gpui::{
    App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, point, px, size,
};
use gpui_kit::{application, init, open_window};
use std::borrow::Cow;

fn main() {
    application().with_assets(Assets).run(|cx: &mut App| {
        init(cx);
        let _ = cx.text_system().add_fonts(vec![
            Cow::Borrowed(assets::FONT_SEMIBOLD),
            Cow::Borrowed(assets::FONT_BOLD),
        ]);
        cx.bind_keys(key_bindings());
        // Dev identity: never registers fastube:// and never touches the installed fork.
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(80.), px(60.)),
                size: size(px(WINDOW_START.0), px(WINDOW_START.1)),
            })),
            titlebar: Some(TitlebarOptions {
                appears_transparent: true,
                ..Default::default()
            }),
            window_min_size: Some(size(px(WINDOW_MIN.0), px(WINDOW_MIN.1))),
            ..Default::default()
        };
        open_window(opts, cx, |window, cx| cx.new(|cx| AppView::new(window, cx)))
            .detach_and_log_err(cx);
    });
}
