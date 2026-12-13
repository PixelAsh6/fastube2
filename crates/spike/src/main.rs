// M0 spike: proves the lineage builds and renders on this machine and answers the
// go/no-go questions: custom title bar with our caption pill, gradient surfaces,
// virtualized 5,000-row list, one animation, text crispness, idle cost.

use gpui_kit::{AnimationExt, application, init, open_window};
// gpui-pre publishes its library under the name `gpui`.
use gpui::prelude::*;
use gpui::{
    Animation, App, Bounds, Context, ElementId, FontWeight, IntoElement, Render, Rgba,
    TitlebarOptions, Window, WindowBounds, WindowOptions, div, linear_color_stop, linear_gradient,
    point, px, rgb, rgba, size, uniform_list,
};
use std::time::Duration;

const ACCENT_A: u32 = 0x45D8C8;
const ACCENT_B: u32 = 0x17455E;
const ROWS: usize = 5_000;

struct Spike;

impl Render for Spike {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(linear_gradient(
                180.,
                linear_color_stop(rgb(ACCENT_A), 0.),
                linear_color_stop(rgb(0x0B0A0C), 1.),
            ))
            .child(title_strip())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(sidebar())
                    .child(
                        div().flex_1().min_w_0().h_full().child(
                            uniform_list("rows", ROWS, move |range, _window, _cx| {
                                (range.start..range.end).map(row).collect::<Vec<_>>()
                            })
                            .h_full(),
                        ),
                    ),
            )
            .child(player_bar())
    }
}

fn title_strip() -> impl IntoElement {
    div()
        .h(px(56.))
        .flex()
        .flex_row()
        .items_center()
        .px(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().text_color(white()).child("FasTUBE spike"))
                .child(
                    div()
                        .text_color(rgba(0xffffff4d))
                        .text_size(px(12.))
                        .child("M0 lineage check"),
                ),
        )
        // our caption pill, flush top-right, only the bottom-left corner rounded
        .child(
            div()
                .ml_auto()
                .flex()
                .items_center()
                .h(px(34.))
                .pl(px(8.))
                .pr(px(4.))
                .bg(rgb(0x211C26))
                .border_r_0()
                .border_t_0()
                .rounded_bl(px(16.))
                .child(
                    div()
                        .size(px(24.))
                        .rounded_full()
                        .bg(rgb(0xA24DFF))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.))
                        .text_color(white())
                        .child("P"),
                )
                .child(div().w(px(1.)).h(px(18.)).mx(px(6.)).bg(rgba(0xffffff1f)))
                .child(cap_button(
                    0,
                    |window, _| window.minimize_window(),
                    cap_minus(),
                ))
                .child(cap_button(
                    1,
                    |window, _| window.zoom_window(),
                    cap_square(),
                ))
                .child(cap_button(2, close, cap_x())),
        )
}

fn cap_button(
    id: u64,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
    glyph: impl IntoElement,
) -> impl IntoElement {
    div()
        .id(ElementId::NamedInteger("cap".into(), id))
        .w(px(30.))
        .h(px(26.))
        .rounded(px(13.))
        .flex()
        .items_center()
        .justify_center()
        .text_color(rgba(0xffffffb3))
        .hover(|s| s.bg(rgb(0x2C2632)).text_color(white()))
        .cursor_pointer()
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(glyph)
}

fn close(window: &mut Window, _cx: &mut App) {
    window.remove_window();
}

fn cap_minus() -> impl IntoElement {
    div().w(px(12.)).h(px(1.5)).rounded_full().bg(white())
}

fn cap_square() -> impl IntoElement {
    div()
        .size(px(11.))
        .border_1()
        .border_color(white())
        .rounded(px(3.5))
}

fn cap_x() -> impl IntoElement {
    div().text_size(px(12.)).child("✕")
}

fn sidebar() -> impl IntoElement {
    let playlists = [
        ("Trap", "341 tracks"),
        ("Vremuri Bune", "287 tracks"),
        ("Electro & H4rd", "416 tracks"),
        ("Ash | Metal", "1,583 tracks"),
    ];
    div()
        .w(px(236.))
        .h_full()
        .flex()
        .flex_col()
        .bg(rgba(0x00000059))
        .child(
            div()
                .px(px(10.))
                .pt(px(4.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(nav_item("Home", true))
                .child(nav_item("Explore", false))
                .child(nav_item("Library", false)),
        )
        .child(div().mx(px(16.)).my(px(12.)).h(px(1.)).bg(rgba(0xffffff38)))
        .child(
            div()
                .px(px(20.))
                .pb(px(6.))
                .text_size(px(11.))
                .text_color(rgba(0xffffffa8))
                .child("PLAYLISTS"),
        )
        .child(
            div().flex_1().min_h_0().children(
                playlists
                    .iter()
                    .map(|(n, t)| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .px(px(10.))
                            .py(px(6.))
                            .mx(px(8.))
                            .rounded(px(8.))
                            .hover(|s| s.bg(rgba(0xffffff1a)))
                            .child(div().size(px(34.)).rounded(px(6.)).bg(rgb(0x8a63d2)))
                            .child(
                                div().min_w_0().child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(white())
                                        .truncate()
                                        .child(*n),
                                ),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgba(0xffffff9e))
                                    .child(*t),
                            )
                    })
                    .collect::<Vec<_>>(),
            ),
        )
}

fn nav_item(name: &'static str, active: bool) -> impl IntoElement {
    div()
        .px(px(12.))
        .py(px(9.))
        .rounded(px(8.))
        .text_size(px(14.))
        .text_color(if active { white() } else { rgba(0xffffffd9) })
        .when(active, |s| {
            s.bg(rgba(0xffffff29)).font_weight(FontWeight::SEMIBOLD)
        })
        .hover(|s| s.bg(rgba(0xffffff1a)))
        .child(name)
}

fn row(i: usize) -> impl IntoElement {
    let hues = [0x45D8C8, 0xFF7A4D, 0xA24DFF, 0xE8B84B, 0x7ac943, 0xe04b2f];
    div()
        .id(ElementId::NamedInteger("row".into(), i as u64))
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(24.))
        .py(px(6.))
        .hover(|s| s.bg(rgba(0xffffff14)))
        .child(
            div()
                .size(px(36.))
                .rounded(px(6.))
                .bg(rgb(hues[i % hues.len()])),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(white())
                        .child(format!("Track {:05}", i)),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(rgba(0xffffff99))
                        .child(format!("Artist {:05}", i)),
                ),
        )
}

fn player_bar() -> impl IntoElement {
    div()
        .h(px(88.))
        .relative()
        .bg(rgb(ACCENT_B))
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .h(px(3.))
                .w(px(35.))
                .bg(rgb(ACCENT_A)),
        )
        .child(
            div()
                .h_full()
                .px(px(16.))
                .flex()
                .items_center()
                .gap(px(12.))
                .child(div().size(px(54.)).rounded(px(8.)).bg(rgb(0x0f3b52)))
                .child(
                    div().flex().flex_col().child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(white())
                            .child("The Edge of the World"),
                    ),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .id("play")
                        .size(px(44.))
                        .rounded_full()
                        .bg(white())
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(0x111111))
                        .text_size(px(16.))
                        .with_animation(
                            "pulse",
                            Animation::new(Duration::from_millis(700)),
                            |el, delta| el.opacity(0.55 + delta * 0.45),
                        )
                        .child("P"),
                )
                .child(div().w(px(160.))),
        )
}

fn white() -> Rgba {
    rgba(0xffffffff)
}

fn main() {
    application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx: &mut App| {
            init(cx);
            let opts = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(80.), px(60.)),
                    size: size(px(1180.), px(780.)),
                })),
                titlebar: Some(TitlebarOptions {
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_min_size: Some(size(px(720.), px(520.))),
                ..Default::default()
            };
            open_window(opts, cx, |_, cx| cx.new(|_| Spike)).detach_and_log_err(cx);
        });
}
