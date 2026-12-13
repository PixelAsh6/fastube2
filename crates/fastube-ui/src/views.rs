// Shell views: sidebar (with its own gradient header), top bar, player bar.
// All click handlers arrive as cx.listener(...) closures built at the call site.

use crate::appview::AppView;
use crate::assets::icon;
use crate::state::Route;
use crate::theme::darken;
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, ElementId, FontWeight, IntoElement, SharedString, Styled, Window, div,
    linear_color_stop, linear_gradient, px, relative, rgb, rgba, svg,
};

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static>;

pub fn ic(name: &str, size: f32, color: gpui::Rgba) -> impl IntoElement {
    svg().path(icon(name)).text_color(color).size(px(size))
}

pub fn fmt_secs(s: f64) -> String {
    let s = s.floor() as i64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Flexible empty region of the custom title bars: click-drag moves the window.
/// gpui's start_window_move is an EMPTY STUB in this Windows backend, so the classic
/// Win32 trick is used instead: release the mouse capture, then send a non-client
/// left-button-down with HTCAPTION, which hands the drag to the window manager.
pub fn drag_spacer(hwnd: isize) -> impl IntoElement {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows::Win32::UI::WindowsAndMessaging::{HTCAPTION, SendMessageW, WM_NCLBUTTONDOWN};
    div().flex_1().min_w_0().h_full().on_mouse_down(
        gpui::MouseButton::Left,
        move |_ev, _window, _cx| unsafe {
            let _ = ReleaseCapture();
            SendMessageW(
                HWND(hwnd as *mut _),
                WM_NCLBUTTONDOWN,
                Some(WPARAM(HTCAPTION as usize)),
                Some(LPARAM(0)),
            );
        },
    )
}

/// Brand mark per the reference: YouTube-shaped rounded rectangle, purple radial falloff
/// faked with two nested rounded rects, white V glyph as a mono svg (GPUI masks svgs to
/// one color, so the glyph carries all white shapes in a single path set).
pub fn logo_mark(size: f32) -> impl IntoElement {
    let w = size * 1.35;
    let h = size;
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .rounded(px(h * 0.30))
        .bg(rgb(0x8B3FE8))
        .child(
            div()
                .absolute()
                .left(px(w * 0.025))
                .top(px(h * 0.025))
                .w(px(w * 0.95))
                .h(px(h * 0.95))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    svg()
                        .path(SharedString::from("icons/fastube-glyph.svg"))
                        .w(px(w * 0.95))
                        .h(px(h * 0.95))
                        .text_color(rgb(0xFFFFFF)),
                ),
        )
}

impl AppView {
    // ---------- sidebar: ONE gradient from the header row to the player bar ----------

    pub fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let w = if self.folded { 72. } else { 236. };
        let grad = linear_gradient(
            180.,
            linear_color_stop(t.accent_a(), 0.),
            linear_color_stop(darken(self.accent.pair_rgb().1, 0.85), 1.),
        );
        div()
            .w(px(w))
            .h_full()
            .flex()
            .flex_col()
            .bg(grad)
            .text_color(rgba(0xFFFFFFFF))
            .child(self.sidebar_header(cx))
            .when(!self.folded, |s| {
                s.child(
                    div()
                        .flex()
                        .flex_col()
                        .px(px(8.))
                        .pt(px(4.))
                        .gap(px(2.))
                        .child(self.nav_item(
                            "nav-home",
                            "home",
                            "Home",
                            self.nav_click(Route::Home, cx),
                            self.route() == Route::Home,
                        ))
                        .child(self.nav_item(
                            "nav-explore",
                            "compass",
                            "Explore",
                            self.nav_click(Route::Explore, cx),
                            self.route() == Route::Explore,
                        ))
                        .child(self.nav_item(
                            "nav-library",
                            "library",
                            "Library",
                            self.nav_click(Route::Library, cx),
                            self.route() == Route::Library,
                        )),
                )
                .child(div().mx(px(16.)).my(px(12.)).h(px(1.)).bg(rgba(0xFFFFFF38)))
                .child(
                    div()
                        .px(px(20.))
                        .pb(px(6.))
                        .text_size(px(11.))
                        .text_color(rgba(0xFFFFFFA8))
                        .child("PLAYLISTS"),
                )
                .child(
                    div().flex_1().min_h_0().children(
                        crate::state::playlists()
                            .iter()
                            .enumerate()
                            .map(|(i, p)| {
                                let on = Box::new(cx.listener(|this, _, _, cx| {
                                    this.toast("Your playlists arrive with sign-in (M4)");
                                    cx.notify();
                                }));
                                self.playlist_row(i as u64, p.clone(), on)
                            })
                            .collect::<Vec<_>>(),
                    ),
                )
            })
            .when(self.folded, |s| {
                s.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .pt(px(4.))
                        .gap(px(2.))
                        .child(self.nav_icon(
                            "nvi-home",
                            "home",
                            self.nav_click(Route::Home, cx),
                            self.route() == Route::Home,
                        ))
                        .child(self.nav_icon(
                            "nvi-explore",
                            "compass",
                            self.nav_click(Route::Explore, cx),
                            self.route() == Route::Explore,
                        ))
                        .child(self.nav_icon(
                            "nvi-library",
                            "library",
                            self.nav_click(Route::Library, cx),
                            self.route() == Route::Library,
                        ))
                        .children(
                            crate::state::playlists()
                                .iter()
                                .take(4)
                                .enumerate()
                                .map(|(i, p)| {
                                    div()
                                        .id(ElementId::NamedInteger("fpl".into(), i as u64))
                                        .mt(px(6.))
                                        .size(px(34.))
                                        .rounded(px(6.))
                                        .bg(rgb(p.art))
                                        .cursor_pointer()
                                        .hover(|s| s.opacity(0.85))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toast("Your playlists arrive with sign-in (M4)");
                                            cx.notify();
                                        }))
                                })
                                .collect::<Vec<_>>(),
                        ),
                )
            })
    }

    fn sidebar_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .h(px(56.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .child(
                div()
                    .id("burger")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(32.))
                    .rounded(px(16.))
                    .hover(|s| s.bg(rgba(0xFFFFFF1F)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.folded = !this.folded;
                        cx.notify();
                    }))
                    .child(ic("menu", 18., rgba(0xFFFFFFFF))),
            )
            .child(logo_mark(30.))
            .when(!self.folded, |s| {
                s.child(
                    div()
                        .font_family("Figtree")
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(17.))
                        .child("FasTUBE"),
                )
            })
            .child(drag_spacer(self.hwnd))
    }

    fn nav_item(
        &self,
        id: &'static str,
        icon_name: &str,
        label: &'static str,
        on: OnClick,
        active: bool,
    ) -> impl IntoElement {
        div()
            .id(id)
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .py(px(9.))
            .rounded(px(8.))
            .text_size(px(14.))
            .when(active, |s| {
                s.bg(rgba(0xFFFFFF29))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xFFFFFFFF))
            })
            .when(!active, |s| s.text_color(rgba(0xFFFFFFD9)))
            .hover(|s| s.bg(rgba(0xFFFFFF1A)))
            .on_click(on)
            .child(ic(icon_name, 18., rgba(0xFFFFFFFF)))
            .child(label)
    }

    fn nav_icon(
        &self,
        id: &'static str,
        icon_name: &str,
        on: OnClick,
        active: bool,
    ) -> impl IntoElement {
        div()
            .id(id)
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .size(px(40.))
            .rounded(px(10.))
            .when(active, |s| s.bg(rgba(0xFFFFFF29)))
            .hover(|s| s.bg(rgba(0xFFFFFF1A)))
            .on_click(on)
            .child(ic(icon_name, 18., rgba(0xFFFFFFFF)))
    }

    fn nav_click(&self, route: Route, cx: &mut Context<Self>) -> OnClick {
        Box::new(cx.listener(move |this, _, _, cx| {
            this.navigate(route.clone());
            cx.notify();
        }))
    }

    fn playlist_row(&self, i: u64, p: crate::state::PlaylistRow, on: OnClick) -> impl IntoElement {
        div()
            .id(ElementId::NamedInteger("pl".into(), i))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(6.))
            .mx(px(8.))
            .mb(px(2.))
            .rounded(px(8.))
            .hover(|s| s.bg(rgba(0xFFFFFF1A)))
            .on_click(on)
            .child(div().size(px(36.)).rounded(px(6.)).bg(rgb(p.art)))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgba(0xFFFFFFFF))
                            .truncate()
                            .child(p.name),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgba(0xFFFFFF9E))
                            .child(format!("{} - {}", p.owner, p.meta)),
                    ),
            )
    }

    // ---------- top bar (transparent over the content gradient) ----------

    pub fn top_bar(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let can_back = self.hist_pos > 0;
        let can_fwd = self.hist_pos + 1 < self.history.len();
        div()
            .h(px(56.))
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .pl(px(8.))
            .child(self.tbtn(
                "tb-back",
                "chev-left",
                can_back,
                cx.listener(|this, _, _, cx| {
                    if this.hist_pos > 0 {
                        this.hist_pos -= 1;
                        cx.notify();
                    }
                }),
            ))
            .child(self.tbtn(
                "tb-fwd",
                "chev-right",
                can_fwd,
                cx.listener(|this, _, _, cx| {
                    if this.hist_pos + 1 < this.history.len() {
                        this.hist_pos += 1;
                        cx.notify();
                    }
                }),
            ))
            .child(self.tbtn(
                "tb-refresh",
                "refresh",
                true,
                cx.listener(|this, _, _, cx| {
                    this.toast("Reloaded");
                    cx.notify();
                }),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .max_w(px(560.))
                    .mx(px(10.))
                    .h(px(38.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .rounded(px(19.))
                    .bg(t.surface())
                    .border_1()
                    .border_color(t.line())
                    .child(ic("search", 16., t.fg3()))
                    .child(
                        gpui_kit::component::input::Input::new(&self.search)
                            .h_full()
                            .flex_1(),
                    ),
            )
            .child(drag_spacer(self.hwnd))
            .child(
                // caption pill: flush with the window top-right corner
                div()
                    .h(px(56.))
                    .flex()
                    .flex_none()
                    .items_start()
                    .ml_auto()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .h(px(34.))
                            .pl(px(8.))
                            .pr(px(4.))
                            .bg(t.raised())
                            .border_1()
                            .border_color(t.line())
                            .border_r_0()
                            .border_t_0()
                            .rounded_bl(px(16.))
                            .child(
                                div()
                                    .id("pfp")
                                    .cursor_pointer()
                                    .size(px(24.))
                                    .rounded_full()
                                    .bg(rgb(0xA24DFF))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|s| s.opacity(0.9))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings_open = true;
                                        this.settings_tab = 3;
                                        cx.notify();
                                    }))
                                    .child(ic("user", 13., rgba(0xFFFFFFFF))),
                            )
                            .child(div().w(px(1.)).h(px(18.)).mx(px(6.)).bg(rgba(0xFFFFFF40)))
                            .child(self.cap_btn(
                                "cap-min",
                                "minus",
                                cx.listener(|_, _, window, _| {
                                    window.minimize_window();
                                }),
                            ))
                            .child(self.cap_btn(
                                "cap-max",
                                "square",
                                cx.listener(|this, _, window, _| {
                                    // gpui's zoom() only maximizes (SW_MAXIMIZE, no
                                    // toggle); restoring needs the raw ShowWindow call.
                                    if window.is_maximized() {
                                        use windows::Win32::Foundation::HWND;
                                        use windows::Win32::UI::WindowsAndMessaging::{
                                            SW_RESTORE, ShowWindowAsync,
                                        };
                                        unsafe {
                                            let _ = ShowWindowAsync(
                                                HWND(this.hwnd as *mut _),
                                                SW_RESTORE,
                                            );
                                        }
                                    } else {
                                        window.zoom_window();
                                    }
                                }),
                            ))
                            .child(self.cap_btn(
                                "cap-close",
                                "x",
                                cx.listener(|_, _, window, _| {
                                    window.remove_window();
                                }),
                            )),
                    ),
            )
    }

    fn tbtn(
        &self,
        id: &'static str,
        icon_name: &str,
        enabled: bool,
        on: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .cursor_pointer()
            .size(px(34.))
            .rounded(px(17.))
            .flex()
            .items_center()
            .justify_center()
            .text_color(rgba(0xFFFFFFD9))
            .when(enabled, |s| {
                s.hover(move |s| s.bg(rgba(0xFFFFFF26)).text_color(rgba(0xFFFFFFFF)))
            })
            .when(!enabled, |s| s.opacity(0.35))
            .on_click(on)
            // GPUI svg paints only from the color set ON the svg element; pass it explicitly.
            // White-ish (not fg2 grey): the top bar sits on the bright accent gradient.
            .child(ic(
                icon_name,
                17.,
                if enabled {
                    rgba(0xFFFFFFD9)
                } else {
                    rgba(0xFFFFFF4D)
                },
            ))
    }

    fn cap_btn(
        &self,
        id: &'static str,
        icon_name: &str,
        on: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> impl IntoElement {
        let t = self.theme();
        div()
            .id(id)
            .cursor_pointer()
            .w(px(30.))
            .h(px(26.))
            .rounded(px(13.))
            .flex()
            .items_center()
            .justify_center()
            .text_color(t.fg2())
            .hover(move |s| s.bg(t.hover()).text_color(t.fg()))
            .on_click(on)
            .child(ic(icon_name, 13., t.fg2()))
    }

    // ---------- player bar ----------

    pub fn player_bar(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let (pos, dur) = self.audio_pos_dur();
        let playing = if self.audio_active() {
            self.audio_playing()
        } else {
            self.clock.playing()
        };
        let white = rgba(0xFFFFFFFF);
        let play_icon = if playing { "pause" } else { "play" };

        div()
            .h(px(88.))
            .flex_none()
            .relative()
            .bg(t.bar())
            .text_color(white)
            // progress line on the top edge (accent_a), click-to-seek in 24 steps
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(3.))
                    .bg(rgba(0xFFFFFF40))
                    .child(
                        div()
                            .h_full()
                            .w(relative((pos / dur) as f32))
                            .bg(t.accent_a()),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(12.))
                    .flex()
                    .children(
                        (0..24)
                            .map(|i| {
                                div()
                                    .id(ElementId::NamedInteger("seek".into(), i))
                                    .flex_1()
                                    .h_full()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgba(0xFFFFFF26)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.audio_seek_frac((i as f64 + 0.5) / 24.);
                                        cx.notify();
                                    }))
                            })
                            .collect::<Vec<_>>(),
                    ),
            )
            .child(
                div()
                    .h_full()
                    .w_full()
                    .px(px(24.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.))
                    // left zone: cover + title/artist, then the small buttons to the RIGHT
                    // of the text; flex_1 so the center zone sits at true width middle.
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child({
                                let art = self
                                    .current_stream
                                    .as_ref()
                                    .and_then(|s| s.covers.first().cloned())
                                    .and_then(|url| self.art.get_by_key(&url))
                                    .or_else(|| {
                                        self.audio_playlist
                                            .get(self.audio_idx)
                                            .and_then(|p| self.art.get(p))
                                    });
                                match art {
                                    Some(img) => gpui::img(crate::art::source(img))
                                        .size(px(54.))
                                        .flex_none()
                                        .rounded(px(8.))
                                        .overflow_hidden()
                                        .into_any_element(),
                                    None => div()
                                        .size(px(54.))
                                        .flex_none()
                                        .rounded(px(8.))
                                        .bg(rgb(0x0F3B52))
                                        .into_any_element(),
                                }
                            })
                            .child({
                                let (title, artist) = self.now_playing_label();
                                div()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(rgba(0xFFFFFF9E))
                                            .truncate()
                                            .child(artist),
                                    )
                            })
                            .child(
                                div()
                                    .flex_none()
                                    .flex()
                                    .gap(px(4.))
                                    .child(self.pbtn_small(
                                        "pb-listplus",
                                        "list-plus",
                                        false,
                                        cx.listener(|this, _, _, cx| {
                                            this.toast("Add to playlist (M4)");
                                            cx.notify();
                                        }),
                                    ))
                                    .child(self.pbtn_small(
                                        "pb-more",
                                        "more",
                                        false,
                                        cx.listener(|this, _, _, cx| {
                                            this.toast("Song menu (M5)");
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    )
                    // center zone: the five transport controls, play at true width middle
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(self.pbtn(
                                "pb-shuf",
                                "shuffle",
                                self.shuffle,
                                cx.listener(|this, _, _, cx| {
                                    this.shuffle = !this.shuffle;
                                    cx.notify();
                                }),
                            ))
                            .child(self.pbtn(
                                "pb-prev",
                                "skip-back",
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.audio_prev();
                                    cx.notify();
                                }),
                            ))
                            .child(
                                div()
                                    .id("playpause")
                                    .cursor_pointer()
                                    .size(px(44.))
                                    .rounded_full()
                                    .bg(white)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(rgb(0x111111))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.audio_toggle();
                                        cx.notify();
                                    }))
                                    .child(ic(play_icon, 18., rgba(0x111111FF))),
                            )
                            .child(self.pbtn(
                                "pb-next",
                                "skip-fwd",
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.audio_next();
                                    cx.notify();
                                }),
                            ))
                            .child(self.pbtn(
                                "pb-repeat",
                                "repeat",
                                self.repeat,
                                cx.listener(|this, _, _, cx| {
                                    this.repeat = !this.repeat;
                                    cx.notify();
                                }),
                            )),
                    )
                    // right zone: time, mute, volume, devices/lyrics/queue/fullscreen
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .justify_end()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgba(0xFFFFFFC2))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(format!("{} / {}", fmt_secs(pos), fmt_secs(dur))),
                            )
                            .child(self.pbtn(
                                if self.muted { "pb-mute" } else { "pb-vol" },
                                if self.muted { "volume-x" } else { "volume-2" },
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.muted = !this.muted;
                                    this.audio_push_gain();
                                    cx.notify();
                                }),
                            ))
                            .child(
                                div()
                                    .w(px(110.))
                                    .h(px(4.))
                                    .rounded(px(2.))
                                    .bg(rgba(0xFFFFFF4D))
                                    .relative()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(self.volume as f32 / 100.))
                                            .rounded(px(2.))
                                            .bg(white),
                                        // (click zones below set discrete steps; drag comes with a real slider study)
                                    )
                                    .child(
                                        div().absolute().inset_0().flex().children(
                                            (0..12)
                                                .map(|i| {
                                                    div()
                                                        .id(ElementId::NamedInteger(
                                                            "vseg".into(),
                                                            i,
                                                        ))
                                                        .flex_1()
                                                        .h_full()
                                                        .cursor_pointer()
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.volume =
                                                                    ((i + 1) * 100 / 12) as i32;
                                                                this.audio_push_gain();
                                                                cx.notify();
                                                            },
                                                        ))
                                                })
                                                .collect::<Vec<_>>(),
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgba(0xFFFFFFE6))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(format!("{}%", self.volume)),
                            )
                            .child(self.pbtn(
                                "pb-devices",
                                "devices",
                                self.devices_open,
                                cx.listener(|this, _, _, cx| {
                                    this.devices_open = !this.devices_open;
                                    cx.notify();
                                }),
                            ))
                            .child(self.pbtn(
                                "pb-lyrics",
                                "mic",
                                self.lyrics_lit,
                                cx.listener(|this, _, _, cx| {
                                    this.lyrics_lit = !this.lyrics_lit;
                                    if this.lyrics_lit {
                                        this.queue_lit = false;
                                    }
                                    this.toast("Lyrics panel lands in M5");
                                    cx.notify();
                                }),
                            ))
                            .child(self.pbtn(
                                "pb-queue",
                                "queue",
                                self.queue_lit,
                                cx.listener(|this, _, _, cx| {
                                    this.queue_lit = !this.queue_lit;
                                    if this.queue_lit {
                                        this.lyrics_lit = false;
                                    }
                                    this.toast("Queue panel lands in M5");
                                    cx.notify();
                                }),
                            ))
                            .child(self.pbtn(
                                "pb-fullscreen",
                                "fullscreen",
                                false,
                                cx.listener(|this, _, _, cx| {
                                    this.toast("Fullscreen lands in M6");
                                    cx.notify();
                                }),
                            )),
                    ),
            )
    }

    fn pbtn_small(
        &self,
        id: &'static str,
        icon_name: &str,
        lit: bool,
        on: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> impl IntoElement {
        let t = self.theme();
        div()
            .id(id)
            .cursor_pointer()
            .size(px(26.))
            .rounded(px(13.))
            .flex()
            .items_center()
            .justify_center()
            .text_color(if lit { t.accent_a() } else { rgba(0xFFFFFFC2) })
            .hover(|s| s.bg(rgba(0xFFFFFF26)))
            .on_click(on)
            .child(ic(
                icon_name,
                14.,
                if lit { t.accent_a() } else { rgba(0xFFFFFFC2) },
            ))
    }

    fn pbtn(
        &self,
        id: &'static str,
        icon_name: &str,
        lit: bool,
        on: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> impl IntoElement {
        let t = self.theme();
        div()
            .id(id)
            .cursor_pointer()
            .size(px(36.))
            .rounded(px(18.))
            .flex()
            .items_center()
            .justify_center()
            .text_color(if lit { t.accent_a() } else { rgba(0xFFFFFFD9) })
            .hover(|s| s.bg(rgba(0xFFFFFF26)).text_color(rgba(0xFFFFFFFF)))
            .on_click(on)
            .child(ic(
                icon_name,
                17.,
                if lit { t.accent_a() } else { rgba(0xFFFFFFD9) },
            ))
    }
}
