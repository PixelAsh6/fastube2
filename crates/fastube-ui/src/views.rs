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
                    div()
                        .flex_1()
                        .min_h_0()
                        .children(self.sidebar_playlists(cx)),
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
                        .children(self.rail_playlist_squares(cx)),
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
            .h(px(42.))
            .rounded(px(8.))
            .text_size(px(15.))
            .when(active, |s| {
                s.bg(rgba(0xFFFFFF29))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgba(0xFFFFFFFF))
            })
            .when(!active, |s| s.text_color(rgba(0xFFFFFFD9)))
            .hover(|s| s.bg(rgba(0xFFFFFF1A)))
            .on_click(on)
            .child(ic(icon_name, 19., rgba(0xFFFFFFFF)))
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
            .size(px(42.))
            .rounded(px(10.))
            .when(active, |s| s.bg(rgba(0xFFFFFF29)))
            .hover(|s| s.bg(rgba(0xFFFFFF1A)))
            .on_click(on)
            .child(ic(icon_name, 19., rgba(0xFFFFFFFF)))
    }

    fn nav_click(&self, route: Route, cx: &mut Context<Self>) -> OnClick {
        Box::new(cx.listener(move |this, _, _, cx| {
            this.navigate(route.clone());
            cx.notify();
        }))
    }

    /// Folded-rail playlist squares (real signed-in playlists only).
    fn rail_playlist_squares(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let mut out = Vec::new();
        let mut i = 0u64;
        for meta in self.saved_playlists.iter().take(4) {
            let Some(pid) = meta.playlist_id.clone() else {
                continue;
            };
            let art = meta
                .cover_url
                .as_deref()
                .and_then(|u| self.art.get_by_key(u));
            let on = Box::new(cx.listener(move |this, _, _, cx| {
                this.open_playlist(pid.clone());
                cx.notify();
            }));
            out.push(
                div()
                    .id(ElementId::NamedInteger("fpl".into(), i))
                    .mt(px(6.))
                    .size(px(34.))
                    .rounded(px(6.))
                    .overflow_hidden()
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.85))
                    .on_click(on)
                    .child(match art {
                        Some(img) => gpui::img(crate::art::source(img))
                            .size_full()
                            .into_any_element(),
                        None => div().size_full().bg(rgba(0xFFFFFF22)).into_any_element(),
                    })
                    .into_any_element(),
            );
            i += 1;
        }
        out
    }

    /// Real signed-in playlists for the sidebar: the saved-playlists list (line 2 is
    /// YouTube's own "Owner - N tracks" subtitle). Falls back to library carousel
    /// items while the saved list is empty.
    fn sidebar_playlists(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        struct Row {
            pid: String,
            name: String,
            line2: String,
            art: Option<std::sync::Arc<gpui::RenderImage>>,
        }
        let mut rows: Vec<Row> = self
            .saved_playlists
            .iter()
            .filter_map(|meta| {
                let pid = meta.playlist_id.clone()?;
                Some(Row {
                    pid,
                    name: meta.title.clone(),
                    line2: meta.artist.clone(),
                    art: meta
                        .cover_url
                        .as_deref()
                        .and_then(|u| self.art.get_by_key(u)),
                })
            })
            .collect();
        if rows.is_empty()
            && let Some(sections) = self.library_feed.as_ref()
        {
            for section in sections {
                for meta in &section.items {
                    let Some(pid) = meta.playlist_id.clone() else {
                        continue;
                    };
                    rows.push(Row {
                        pid,
                        name: meta.title.clone(),
                        line2: meta.artist.clone(),
                        art: meta
                            .cover_url
                            .as_deref()
                            .and_then(|u| self.art.get_by_key(u)),
                    });
                }
            }
        }
        let mut out = Vec::new();
        for (i, row) in rows.into_iter().enumerate() {
            let Row {
                pid,
                name,
                line2,
                art,
            } = row;
            // The open playlist gets a highlighted pill (parity decision).
            let open = matches!(self.route(), crate::state::Route::Playlist(id) if id == pid);
            let on = Box::new(cx.listener(move |this, _, _, cx| {
                this.open_playlist(pid.clone());
                cx.notify();
            }));
            out.push(
                div()
                    .id(ElementId::NamedInteger("pl".into(), i as u64))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(6.))
                    .mx(px(8.))
                    .mb(px(2.))
                    .rounded(px(8.))
                    .when(open, |s| s.bg(rgba(0xFFFFFF24)))
                    .hover(|s| s.bg(rgba(0xFFFFFF1A)))
                    .on_click(on)
                    .child(match art {
                        Some(img) => gpui::img(crate::art::source(img))
                            .size(px(36.))
                            .flex_none()
                            .rounded(px(5.))
                            .overflow_hidden()
                            .into_any_element(),
                        None => div()
                            .size(px(36.))
                            .flex_none()
                            .rounded(px(5.))
                            .bg(rgba(0xFFFFFF22))
                            .into_any_element(),
                    })
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgba(0xFFFFFFFF))
                                    .truncate()
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgba(0xFFFFFF9E))
                                    .truncate()
                                    .child(line2),
                            ),
                    )
                    .into_any_element(),
            );
        }
        out
    }

    // ---------- top bar (transparent over the content gradient) ----------

    pub fn top_bar(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let query = self.search.read(cx).value().trim().to_string();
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
                    this.fetch_home_feed();
                    this.toast("Refreshing feed");
                    cx.notify();
                }),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .max_w(px(560.))
                    .mx(px(10.))
                    .h(px(42.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(14.))
                    .rounded(px(21.))
                    .bg(rgba(0xFFFFFF14))
                    .child(ic("search", 17., t.fg3()))
                    .child(
                        gpui_kit::component::input::Input::new(&self.search)
                            .appearance(false)
                            .h_full()
                            .flex_1(),
                    )
                    .when(!query.is_empty(), |pill| {
                        pill.child(
                            div()
                                .id("search-clear")
                                .cursor_pointer()
                                .size(px(28.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(|s| s.bg(rgba(0xFFFFFF22)))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.search.update(cx, |state, cx| {
                                        state.set_value("", window, cx);
                                    });
                                    cx.notify();
                                }))
                                .child(ic("x", 14., t.fg2())),
                        )
                    }),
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
                                    .child(
                                        match self
                                            .account_photo
                                            .as_deref()
                                            .and_then(|u| self.art.get_by_key(u))
                                        {
                                            Some(img) => gpui::img(crate::art::source(img))
                                                .size_full()
                                                .rounded_full()
                                                .overflow_hidden()
                                                .into_any_element(),
                                            None => {
                                                ic("user", 13., rgba(0xFFFFFFFF)).into_any_element()
                                            }
                                        },
                                    ),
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
                                cx.listener(|this, _, window, _| {
                                    // Close-to-tray: hide instead of exiting (the tray
                                    // Show item restores). Alt+F4 still really exits.
                                    if this.close_to_tray {
                                        crate::tray::hide_window(this.hwnd);
                                    } else {
                                        window.remove_window();
                                    }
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
            .when(!enabled, |s| s.opacity(0.5))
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

    /// Transient context menu: click-away scrim + the item box at the click point.
    pub fn menu_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme();
        let vw = window.viewport_size().width;
        let vh = window.viewport_size().height;
        let Some(menu) = self.menu.clone() else {
            return div().into_any_element();
        };
        let x = menu.x.min(f32::from(vw) - 280.0).max(0.0);
        let y = menu
            .y
            .min(f32::from(vh) - (menu.items.len() as f32 * 40.0 + 20.0))
            .max(0.0);
        let items = menu.items;
        div()
            .id("menu-scrim")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _, _, cx| {
                this.close_menu();
                cx.notify();
            }))
            .child(
                div()
                    .id("menu-box")
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(260.))
                    .rounded(px(14.))
                    .bg(rgba(0x2A252EEE))
                    .border_1()
                    .border_color(t.line())
                    .p(px(6.))
                    .shadow_sm()
                    .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                    .children(items.into_iter().enumerate().map(|(i, item)| {
                        div()
                            .id(gpui::ElementId::NamedInteger("mi".into(), i as u64))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .px(px(12.))
                            .h(px(36.))
                            .rounded(px(8.))
                            .text_size(px(13.5))
                            .text_color(t.fg())
                            .hover(move |s| s.bg(rgba(0xFFFFFF14)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run_menu_action(item.action.clone(), cx);
                                this.close_menu();
                                cx.notify();
                            }))
                            .child(ic(item.icon, 15., t.fg2()))
                            .child(item.label)
                    })),
            )
            .into_any_element()
    }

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
                                        .size(px(60.))
                                        .flex_none()
                                        .rounded(px(6.))
                                        .overflow_hidden()
                                        .into_any_element(),
                                    None => div()
                                        .size(px(60.))
                                        .flex_none()
                                        .rounded(px(6.))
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
                                            .text_size(px(15.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .truncate()
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.5))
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
                                            this.toast("Add to playlist is not wired yet");
                                            cx.notify();
                                        }),
                                    ))
                                    .child(self.pbtn_small(
                                        "pb-more",
                                        "more",
                                        false,
                                        cx.listener(|this, _, _, cx| {
                                            this.toast("Song menu is not wired yet");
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
                                    .size(px(46.))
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
                                match self.repeat_mode {
                                    crate::appview::RepeatMode::One => "repeat-1",
                                    _ => "repeat",
                                },
                                self.repeat_mode != crate::appview::RepeatMode::Off,
                                cx.listener(|this, _, _, cx| {
                                    this.cycle_repeat();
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
                                    .w(px(52.))
                                    .h(px(26.))
                                    .flex()
                                    .items_center()
                                    .px(px(8.))
                                    .rounded(px(13.))
                                    .bg(rgba(0xFFFFFF1A))
                                    .child(
                                        gpui_kit::component::input::Input::new(&self.volume_input)
                                            .appearance(false)
                                            .h_full()
                                            .flex_1(),
                                    ),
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
                                    cx.notify();
                                }),
                            ))
                            .child(self.pbtn(
                                "pb-fullscreen",
                                "fullscreen",
                                true,
                                cx.listener(|this, _, _, cx| {
                                    this.fullscreen = true;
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
            .size(px(44.))
            .rounded(px(22.))
            .flex()
            .items_center()
            .justify_center()
            .text_color(if lit { t.accent_a() } else { rgba(0xFFFFFFC2) })
            .hover(|s| s.bg(rgba(0xFFFFFF26)))
            .on_click(on)
            .child(ic(
                icon_name,
                28.,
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
            .relative()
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
                18.,
                if lit { t.accent_a() } else { rgba(0xFFFFFFD9) },
            ))
            .when(lit, |s| {
                s.child(
                    div()
                        .absolute()
                        .bottom(px(1.))
                        .size(px(2.))
                        .rounded_full()
                        .bg(t.accent_a()),
                )
            })
    }
}

// ---------- M6 fullscreen (F toggles, Q shows the queue column, Esc returns) ----------

impl AppView {
    pub fn fullscreen_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let (title, artist) = self.now_playing_label();
        let (pos, dur) = self.audio_pos_dur();
        let play_icon = if self.audio_playing() {
            "pause"
        } else {
            "play"
        };
        let art = self.current_cover();
        let lyrics = self.lyrics.clone();
        let synced = lyrics.as_ref().map(|l| l.synced).unwrap_or(false);
        let pos_active = lyrics.as_ref().and_then(|l| {
            l.lines
                .iter()
                .position(|line| line.start <= pos && line.end.is_none_or(|end| pos < end))
        });
        let lyric_rows: Vec<(String, f64)> = lyrics
            .as_ref()
            .map(|l| {
                l.lines
                    .iter()
                    .map(|line| (line.text.clone(), line.start))
                    .collect()
            })
            .unwrap_or_default();
        let instrumental = lyrics.as_ref().map(|l| l.instrumental).unwrap_or(false);
        let lyric_loading = self.lyrics_loading;

        // Queue column data (the real queue, not just local files).
        let q_title = title.clone();
        let q_idx = self.queue_idx;
        let q_rows: Vec<String> = self
            .queue
            .iter()
            .map(|t| {
                if t.artist.is_empty() {
                    t.title.clone()
                } else {
                    format!("{} \u{2022} {}", t.title, t.artist)
                }
            })
            .collect();
        let q_len = q_rows.len();
        let view = cx.entity();

        div()
            .id("fs-root")
            .size_full()
            .flex()
            .bg(rgb(0x0A080C))
            .text_color(t.fg())
            .track_focus(&self.focus)
            .on_action(
                cx.listener(|this, _: &crate::appview::CloseOverlay, _, cx| {
                    if this.fs_queue {
                        this.fs_queue = false;
                    } else {
                        this.fullscreen = false;
                    }
                    cx.notify();
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::appview::ToggleFullscreen, _, cx| {
                    this.fullscreen = false;
                    this.fs_queue = false;
                    cx.notify();
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::appview::ToggleFsQueue, _, cx| {
                    this.fs_queue = !this.fs_queue;
                    cx.notify();
                }),
            )
            .on_action(cx.listener(|this, _: &crate::appview::OpenPalette, _, cx| {
                this.palette_open = true;
                cx.notify();
            }))
            // left column: art + transport
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(22.))
                    .p(px(48.))
                    .child(match art {
                        Some(img) => gpui::img(crate::art::source(img))
                            .max_h(px(420.))
                            .max_w(px(420.))
                            .rounded(px(16.))
                            .overflow_hidden()
                            .into_any_element(),
                        None => div()
                            .size(px(320.))
                            .rounded(px(16.))
                            .bg(rgb(0x16131A))
                            .into_any_element(),
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(24.))
                                    .font_family("Figtree")
                                    .font_weight(FontWeight::BOLD)
                                    .truncate()
                                    .max_w(px(560.))
                                    .child(title),
                            )
                            .child(div().text_size(px(15.)).text_color(t.fg2()).child(artist)),
                    )
                    .child(
                        // seek bar: 24 click segments (same pattern as the volume bar)
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .w(px(520.))
                            .child(
                                div()
                                    .id("fs-seek")
                                    .relative()
                                    .h(px(6.))
                                    .rounded(px(3.))
                                    .bg(rgba(0xFFFFFF22))
                                    .child(div().h_full().rounded(px(3.)).bg(t.accent_a()).w(
                                        relative((if dur > 0.0 { pos / dur } else { 0.0 }) as f32),
                                    ))
                                    .child(
                                        div().absolute().inset_0().flex().children(
                                            (0..24)
                                                .map(|i| {
                                                    let view = view.clone();
                                                    let frac = (i as f64 + 1.0) / 24.0;
                                                    div()
                                                        .id(gpui::ElementId::NamedInteger(
                                                            "fsseg".into(),
                                                            i,
                                                        ))
                                                        .flex_1()
                                                        .h_full()
                                                        .cursor_pointer()
                                                        .on_click(move |_, _, app| {
                                                            let view = view.clone();
                                                            view.update(app, |this, cx| {
                                                                this.audio_seek_frac(frac);
                                                                cx.notify();
                                                            });
                                                        })
                                                })
                                                .collect::<Vec<_>>(),
                                        ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .text_size(px(12.))
                                    .text_color(t.fg3())
                                    .child(fmt_secs(pos))
                                    .child(fmt_secs(dur)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(26.))
                            .child(
                                div()
                                    .id("fs-prev")
                                    .cursor_pointer()
                                    .p(px(10.))
                                    .rounded(px(10.))
                                    .text_color(rgba(0xFFFFFFE6))
                                    .hover(|s| s.bg(rgba(0xFFFFFF26)).text_color(rgb(0xFFFFFF)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.audio_prev();
                                        cx.notify();
                                    }))
                                    .child(ic("skip-back", 22., rgba(0xFFFFFFE6))),
                            )
                            .child(
                                div()
                                    .id("fs-play")
                                    .cursor_pointer()
                                    .size(px(64.))
                                    .rounded_full()
                                    .bg(rgb(0xFFFFFF))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(rgb(0x111111))
                                    .hover(|s| s.opacity(0.92))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.audio_toggle();
                                        cx.notify();
                                    }))
                                    .child(ic(play_icon, 24., rgba(0x111111FF))),
                            )
                            .child(
                                div()
                                    .id("fs-next")
                                    .cursor_pointer()
                                    .p(px(10.))
                                    .rounded(px(10.))
                                    .text_color(rgba(0xFFFFFFE6))
                                    .hover(|s| s.bg(rgba(0xFFFFFF26)).text_color(rgb(0xFFFFFF)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.audio_next();
                                        cx.notify();
                                    }))
                                    .child(ic("skip-fwd", 22., rgba(0xFFFFFFE6))),
                            ),
                    ),
            )
            // right column: lyrics (Q animates the queue in as a third column)
            .child(if synced {
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .border_l_1()
                    .border_color(rgba(0xFFFFFF14))
                    .p(px(40.))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .children(
                        lyric_rows
                            .iter()
                            .enumerate()
                            .map(|(i, (text, start))| {
                                let active = Some(i) == pos_active;
                                let view = view.clone();
                                let text = text.clone();
                                let start = *start;
                                div()
                                    .id(gpui::ElementId::NamedInteger("fslyr".into(), i as u64))
                                    .cursor_pointer()
                                    .py(px(6.))
                                    .when(active, |s| {
                                        s.text_color(rgb(0xFFFFFF))
                                            .text_size(px(26.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                    })
                                    .when(!active, |s| {
                                        s.text_color(rgba(0xB9B2BF77)).text_size(px(18.))
                                    })
                                    .on_click(move |_, _, app| {
                                        let view = view.clone();
                                        view.update(app, |this, cx| {
                                            let (_, dur) = this.audio_pos_dur();
                                            if dur > 0.0 {
                                                this.audio_seek_frac(start / dur);
                                            }
                                            cx.notify();
                                        });
                                    })
                                    .child(text)
                            })
                            .collect::<Vec<_>>(),
                    )
            } else {
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .border_l_1()
                    .border_color(rgba(0xFFFFFF14))
                    .p(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(t.fg3())
                            .child(if instrumental {
                                "Instrumental."
                            } else if lyric_loading {
                                "Looking up lyrics..."
                            } else {
                                "No lyrics found for this track."
                            }),
                    )
            })
            .when(self.fs_queue, |s| {
                s.child(
                    div()
                        .id("fs-queue")
                        .w(px(320.))
                        .flex_none()
                        .h_full()
                        .border_l_1()
                        .border_color(rgba(0xFFFFFF14))
                        .p(px(20.))
                        .flex()
                        .flex_col()
                        .overflow_y_scroll()
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(t.fg3())
                                .pb(px(8.))
                                .child("QUEUE"),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.accent_a())
                                .truncate()
                                .pb(px(10.))
                                .child(q_title),
                        )
                        .children((q_idx + 1..q_len).map(|i| {
                            let label = q_rows[i].clone();
                            div()
                                .text_size(px(12.5))
                                .text_color(rgba(0xB9B2BFFF))
                                .truncate()
                                .py(px(5.))
                                .child(label)
                        })),
                )
            })
    }
}
