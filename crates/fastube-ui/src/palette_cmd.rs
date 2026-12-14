// Command palette (Ctrl+K), the settings modal (theme switch lives here), devices popup and
// toasts.

use crate::appview::AppView;
use crate::assets::icon;
use crate::state::Route;
use crate::views::ic;
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, ElementId, FontWeight, IntoElement, Stateful, Styled, Window, div,
    px, relative, rgb, rgba,
};

#[derive(Clone, PartialEq)]
pub enum Cmd {
    Nav(Route),
    ThemeToggle,
    AccentCycle,
    Devices,
    PlayUrl(String),
    Search(String),
    OpenPlaylist(String),
    SettingsTab(usize),
    ToggleLyrics,
    ToggleQueue,
    ToggleFullscreen,
    DownloadCurrent,
    SignOut,
}

struct Entry {
    label: String,
    icon: &'static str,
    cmd: Cmd,
}

fn entries(view: &AppView) -> Vec<Entry> {
    let mut out = vec![
        Entry {
            label: "Home".into(),
            icon: "home",
            cmd: Cmd::Nav(Route::Home),
        },
        Entry {
            label: "Explore".into(),
            icon: "compass",
            cmd: Cmd::Nav(Route::Explore),
        },
        Entry {
            label: "Library".into(),
            icon: "library",
            cmd: Cmd::Nav(Route::Library),
        },
        Entry {
            label: "Settings > Account".into(),
            icon: "user",
            cmd: Cmd::SettingsTab(3),
        },
        Entry {
            label: "Settings > Playback".into(),
            icon: "play",
            cmd: Cmd::SettingsTab(0),
        },
        Entry {
            label: "Settings > Sound".into(),
            icon: "volume-2",
            cmd: Cmd::SettingsTab(1),
        },
        Entry {
            label: "Settings > Appearance".into(),
            icon: "sun",
            cmd: Cmd::ThemeToggle,
        },
        Entry {
            label: "Cycle album-art accent".into(),
            icon: "shuffle",
            cmd: Cmd::AccentCycle,
        },
        Entry {
            label: "Toggle devices popup".into(),
            icon: "devices",
            cmd: Cmd::Devices,
        },
        Entry {
            label: "Toggle lyrics panel".into(),
            icon: "mic",
            cmd: Cmd::ToggleLyrics,
        },
        Entry {
            label: "Toggle queue panel".into(),
            icon: "queue",
            cmd: Cmd::ToggleQueue,
        },
        Entry {
            label: "Toggle fullscreen".into(),
            icon: "fullscreen",
            cmd: Cmd::ToggleFullscreen,
        },
        Entry {
            label: "Download current track".into(),
            icon: "download",
            cmd: Cmd::DownloadCurrent,
        },
    ];
    if view.signed_in {
        out.push(Entry {
            label: "Sign out".into(),
            icon: "x",
            cmd: Cmd::SignOut,
        });
    }
    // Signed-in playlists: saved list first, library carousels as fallback.
    let mut playlist_entries: Vec<(String, String)> = view
        .saved_playlists
        .iter()
        .filter_map(|meta| {
            meta.playlist_id
                .clone()
                .map(|pid| (meta.title.clone(), pid))
        })
        .collect();
    if playlist_entries.is_empty()
        && let Some(sections) = view.library_feed.as_ref()
    {
        for section in sections {
            for meta in &section.items {
                if let Some(pid) = &meta.playlist_id {
                    playlist_entries.push((meta.title.clone(), pid.clone()));
                }
            }
        }
    }
    for (name, pid) in playlist_entries.iter().take(20) {
        out.push(Entry {
            label: name.clone(),
            icon: "library",
            cmd: Cmd::OpenPlaylist(pid.clone()),
        });
    }
    out
}

impl AppView {
    pub fn palette_overlay(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme();
        let query = self.pal_input.read(cx).value().to_lowercase();
        // Paste a YouTube URL: play becomes the top action (user decision, M3).
        let url_id = fastube_core::video_id_from_url(&query);
        // Non-URL text: offer a live YouTube Music search as the top action too.
        let search_query = if url_id.is_none() && !query.trim().is_empty() {
            Some(query.trim().to_string())
        } else {
            None
        };
        let all = entries(self);
        let shown: Vec<(usize, &Entry)> = all
            .iter()
            .enumerate()
            .filter(|(_, e)| e.label.to_lowercase().contains(&query))
            .collect();

        div()
            .id("pal-ov")
            .size_full()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000073))
            .flex()
            .justify_center()
            .items_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.palette_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("pal-box")
                    .opacity(0.7)
                    .w(px(560.))
                    .max_w(relative(0.92))
                    .rounded(px(14.))
                    .bg(t.surface())
                    .border_1()
                    .border_color(t.line())
                    .overflow_hidden()
                    .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                    .child(
                        div()
                            .border_b_1()
                            .border_color(t.line())
                            .h(px(46.))
                            .flex()
                            .items_center()
                            .px(px(16.))
                            .child(
                                gpui_kit::component::input::Input::new(&self.pal_input)
                                    .appearance(false)
                                    .h_full()
                                    .flex_1(),
                            ),
                    )
                    .when_some(search_query, |box_el, q| {
                        let q_label = q.clone();
                        box_el.child(
                            div()
                                .id("pal-search")
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .gap(px(11.))
                                .px(px(14.))
                                .py(px(10.))
                                .mx(px(6.))
                                .rounded(px(8.))
                                .text_size(px(13.))
                                .text_color(t.fg())
                                .bg(rgba(0xFFFFFF14))
                                .hover(move |s| s.bg(t.hover()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.run_cmd(Cmd::Search(q.clone()));
                                    cx.notify();
                                }))
                                .child(svg_icon("search", 16., t.accent_a()))
                                .child(format!("Search YouTube Music: {q_label}")),
                        )
                    })
                    .when_some(url_id, |box_el, id| {
                        let id_label = id.clone();
                        box_el.child(
                            div()
                                .id("pal-url")
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .gap(px(11.))
                                .px(px(14.))
                                .py(px(10.))
                                .mx(px(6.))
                                .rounded(px(8.))
                                .text_size(px(13.))
                                .text_color(t.fg())
                                .bg(rgba(0xFFFFFF14))
                                .hover(move |s| s.bg(t.hover()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.run_cmd(Cmd::PlayUrl(id.clone()));
                                    cx.notify();
                                }))
                                .child(svg_icon("play", 16., t.accent_a()))
                                .child(format!("Play from YouTube: {id_label}")),
                        )
                    })
                    .child(
                        div().py(px(6.)).children(
                            shown
                                .iter()
                                .map(|(i, e)| {
                                    let (label, icn) = (e.label.clone(), e.icon);
                                    let cmd = e.cmd.clone();
                                    div()
                                        .id(ElementId::NamedInteger("pal".into(), *i as u64))
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .gap(px(11.))
                                        .px(px(14.))
                                        .py(px(9.))
                                        .mx(px(6.))
                                        .rounded(px(8.))
                                        .text_size(px(13.))
                                        .text_color(t.fg2())
                                        .hover(move |s| s.bg(t.hover()).text_color(t.fg()))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.run_cmd(cmd.clone());
                                            cx.notify();
                                        }))
                                        .child(svg_icon(icn, 16., t.fg3()))
                                        .child(label)
                                })
                                .collect::<Vec<_>>(),
                        ),
                    ),
            )
    }

    pub fn settings_modal(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme();
        let query = self.settings_search.read(cx).value().trim().to_lowercase();
        // (group, label, icon, tab index) - ytm-rs order with FasTUBE's sections
        let tabs: Vec<(&'static str, &'static str, &'static str, usize)> = vec![
            ("LISTENING", "Playback", "play", 0),
            ("LISTENING", "Sound", "volume-2", 1),
            ("LOOK", "Appearance", "sun", 2),
            ("ACCOUNTS", "Account", "user", 3),
            ("ACCOUNTS", "Connections", "queue", 4),
            ("APP", "General", "gear", 5),
            ("APP", "Downloads", "download", 6),
            ("APP", "Keyboard shortcuts", "keyboard", 7),
            ("APP", "Advanced", "wrench", 8),
            ("APP", "About", "info", 9),
        ];
        let tab = self.settings_tab.min(tabs.len() - 1);
        let current = tabs[tab].1;
        let mut nav = div()
            .id("set-nav")
            .w(px(236.))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(t.line())
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(1.))
            .overflow_y_scroll()
            .child(
                div()
                    .h(px(34.))
                    .mb(px(10.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded(px(9.))
                    .bg(rgba(0xFFFFFF0A))
                    .child(ic("search", 14., t.fg3()))
                    .child(
                        gpui_kit::component::input::Input::new(&self.settings_search)
                            .appearance(false)
                            .h_full()
                            .flex_1(),
                    ),
            );
        let mut last_group = "";
        for (group, label, icon, index) in &tabs {
            if !query.is_empty() && !label.to_lowercase().contains(&query) {
                continue;
            }
            if *group != last_group {
                last_group = group;
                nav = nav.child(
                    div()
                        .pt(px(12.))
                        .pb(px(4.))
                        .px(px(8.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.fg3())
                        .child(*group),
                );
            }
            let on = *index == tab;
            let idx = *index;
            nav = nav.child(
                div()
                    .id(gpui::ElementId::NamedInteger("settab".into(), idx as u64))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(12.))
                    .h(px(32.))
                    .rounded(px(8.))
                    .text_size(px(13.5))
                    .when(on, |s| {
                        s.bg(rgba(0xFFFFFF17))
                            .text_color(t.fg())
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!on, |s| s.text_color(t.fg2()))
                    .hover(move |s| s.bg(rgba(0xFFFFFF0D)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_tab = idx;
                        cx.notify();
                    }))
                    .child(ic(icon, 16., if on { t.accent_a() } else { t.fg2() }))
                    .child(*label),
            );
        }

        let body = match tab {
            5 => self.general_settings(cx).into_any_element(),
            6 => self.downloads_settings(cx).into_any_element(),
            7 => self.shortcuts_settings(cx).into_any_element(),
            8 => self.advanced_settings(cx).into_any_element(),
            9 => self.about_settings(cx).into_any_element(),
            4 => self.connections_settings(cx).into_any_element(),
            3 => self.account_settings(cx).into_any_element(),
            2 => self.appearance_settings(cx).into_any_element(),
            1 => self.sound_settings(cx).into_any_element(),
            _ => self.playback_settings(cx).into_any_element(),
        };

        div()
            .id("set-ov")
            .size_full()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000073))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("set-box")
                    .max_w(px(1180.))
                    .max_h(px(860.))
                    .w(relative(0.9))
                    .h(relative(0.86))
                    .min_w(px(700.))
                    .min_h(px(480.))
                    .flex()
                    .flex_col()
                    .rounded(px(14.))
                    .bg(t.surface())
                    .border_1()
                    .border_color(t.line())
                    .overflow_hidden()
                    .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                    // header: breadcrumb + close
                    .child(
                        div()
                            .h(px(56.))
                            .px(px(24.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .border_b_1()
                            .border_color(t.line())
                            .child(
                                div()
                                    .text_size(px(14.5))
                                    .text_color(t.fg2())
                                    .child("Settings"),
                            )
                            .child(ic("chev-right", 14., t.fg3()))
                            .child(
                                div()
                                    .text_size(px(14.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.fg())
                                    .child(current),
                            )
                            .child(div().flex_1())
                            .child(
                                div()
                                    .id("set-close")
                                    .cursor_pointer()
                                    .p(px(6.))
                                    .rounded(px(8.))
                                    .hover(move |s| s.bg(rgba(0xFFFFFF14)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings_open = false;
                                        cx.notify();
                                    }))
                                    .child(ic("x", 16., t.fg2())),
                            ),
                    )
                    .child(
                        div().flex_1().min_h_0().flex().child(nav).child(
                            div()
                                .id("set-content")
                                .flex_1()
                                .min_w_0()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .items_center()
                                .child(
                                    div()
                                        .max_w(px(760.))
                                        .w_full()
                                        .p(px(32.))
                                        .flex()
                                        .flex_col()
                                        .gap(px(24.))
                                        .child(body),
                                ),
                        ),
                    ),
            )
    }

    // ---- settings building blocks (card rows per the ytm-rs parity spec) ----

    fn setting_card(&self, title: &str, rows: Vec<gpui::AnyElement>) -> impl IntoElement + use<> {
        let t = self.theme();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .text_size(px(17.))
                    .font_family("Figtree")
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.fg())
                    .child(title.to_string()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .rounded(px(14.))
                    .bg(rgba(0xFFFFFF08))
                    .border_1()
                    .border_color(t.line())
                    .children(rows),
            )
    }

    fn setting_row(
        &self,
        label: &str,
        desc: &str,
        control: gpui::AnyElement,
    ) -> impl IntoElement + use<> {
        let t = self.theme();
        div()
            .flex()
            .items_center()
            .gap(px(20.))
            .px(px(20.))
            .py(px(14.))
            .min_h(px(58.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.fg())
                            .child(label.to_string()),
                    )
                    .when(!desc.is_empty(), |col| {
                        col.child(
                            div()
                                .text_size(px(12.5))
                                .text_color(t.fg2())
                                .child(desc.to_string()),
                        )
                    }),
            )
            .child(control)
    }

    fn toggle_control(
        &self,
        on: bool,
        id: &'static str,
        cx: &mut Context<Self>,
        on_change: impl Fn(&mut AppView, &mut Context<AppView>) + 'static,
    ) -> Stateful<Div> {
        let t = self.theme();
        div()
            .id(id)
            .cursor_pointer()
            .w(px(44.))
            .h(px(26.))
            .rounded(px(13.))
            .relative()
            .when(on, |s| s.bg(t.accent_a()))
            .when(!on, |s| s.bg(t.hover()))
            .on_click(cx.listener(move |this, _, _, cx| {
                on_change(this, cx);
                cx.notify();
            }))
            .child(
                div()
                    .absolute()
                    .top(px(3.))
                    .when(on, |k| k.right(px(3.)))
                    .when(!on, |k| k.left(px(3.)))
                    .size(px(20.))
                    .rounded_full()
                    .bg(rgba(0xFFFFFFFF)),
            )
    }

    fn dropdown_control(
        &mut self,
        value: String,
        options: Vec<String>,
        slot: u8,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme();
        let items: Vec<crate::appview::MenuItem> = options
            .into_iter()
            .map(|opt| crate::appview::MenuItem {
                label: opt.clone(),
                icon: "chev-right",
                action: crate::appview::MenuAction::PickOption { slot, value: opt },
            })
            .collect();
        div()
            .id(gpui::ElementId::NamedInteger("setdd".into(), slot as u64))
            .cursor_pointer()
            .h(px(36.))
            .min_w(px(180.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(10.))
            .bg(rgba(0xFFFFFF14))
            .text_size(px(14.))
            .text_color(t.fg())
            .hover(move |s| s.bg(rgba(0xFFFFFF22)))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                let pos = event.position();
                let items = items.clone();
                this.open_menu(f32::from(pos.x), f32::from(pos.y), items);
                cx.notify();
            }))
            .child(div().flex_1().truncate().child(value))
            .child(ic("chev-right", 14., t.fg2()))
    }

    // ---- new tabs ----

    fn general_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let settings = fastube_core::Settings::load();
        let close_toggle =
            self.toggle_control(settings.close_to_tray, "set-close-tray", cx, |this, _cx| {
                let mut settings = fastube_core::Settings::load();
                settings.close_to_tray = !settings.close_to_tray;
                let _ = settings.save();
                this.close_to_tray = settings.close_to_tray;
                this.toast("Takes full effect after a restart");
            });
        let start_page = settings.start_page.clone();
        let dd = self.dropdown_control(
            start_page.clone(),
            vec![
                "Home".to_string(),
                "Explore".to_string(),
                "Library".to_string(),
            ],
            0,
            cx,
        );
        self.setting_card(
            "Window",
            vec![
                self.setting_row(
                    "Close to tray",
                    "Closing the window hides it to the tray instead of exiting.",
                    close_toggle.into_any_element(),
                )
                .into_any_element(),
                self.setting_row(
                    "Open on",
                    "The page FasTUBE opens on at launch.",
                    dd.into_any_element(),
                )
                .into_any_element(),
            ],
        )
        .into_any_element()
    }

    fn downloads_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme();
        let dir = fastube_core::downloads::downloads_dir();
        let dir_text = dir.to_string_lossy().into_owned();
        let dir_for_btn = dir.clone();
        let open_btn = {
            let t = self.theme();
            div()
                .id("set-open-dl")
                .cursor_pointer()
                .h(px(36.))
                .px(px(14.))
                .flex()
                .items_center()
                .rounded(px(10.))
                .bg(rgba(0xFFFFFF14))
                .text_size(px(13.5))
                .text_color(t.fg())
                .hover(move |s| s.bg(rgba(0xFFFFFF22)))
                .on_click(move |_, _, _| {
                    let _ = std::process::Command::new("explorer")
                        .arg(dir_for_btn.to_string_lossy().into_owned())
                        .spawn();
                })
                .child("Open folder")
        };
        let _ = cx;
        self.setting_card(
            "Downloads",
            vec![
                self.setting_row(
                    "Download folder",
                    "Songs download here once, deduped by video id, and play from disk.",
                    div()
                        .text_size(px(13.))
                        .text_color(t.fg2())
                        .truncate()
                        .max_w(px(300.))
                        .child(dir_text)
                        .into_any_element(),
                )
                .into_any_element(),
                self.setting_row(
                    "Folder",
                    "Open the download store in Explorer.",
                    open_btn.into_any_element(),
                )
                .into_any_element(),
            ],
        )
        .into_any_element()
    }

    fn advanced_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let engine_text = if self.resolver.is_some() {
            "InnerTube fast path, yt-dlp fallback ready"
        } else {
            "Resolver unavailable this run"
        };
        let data_dir = fastube_core::downloads::downloads_dir();
        let dir_for_btn = data_dir.clone();
        let t = self.theme();
        let _ = cx;
        self.setting_card(
            "Advanced",
            vec![
                self.setting_row(
                    "Engine",
                    "How streams resolve (fast path with automatic fallback).",
                    div()
                        .text_size(px(13.))
                        .text_color(t.fg2())
                        .child(engine_text.to_string())
                        .into_any_element(),
                )
                .into_any_element(),
                self.setting_row(
                    "Data folder",
                    "Where settings, cache and downloads live.",
                    {
                        let open_btn = div()
                            .id("set-open-data")
                            .cursor_pointer()
                            .h(px(36.))
                            .px(px(14.))
                            .flex()
                            .items_center()
                            .rounded(px(10.))
                            .bg(rgba(0xFFFFFF14))
                            .text_size(px(13.5))
                            .text_color(t.fg())
                            .hover(move |s| s.bg(rgba(0xFFFFFF22)))
                            .on_click(move |_, _, _| {
                                let _ = std::process::Command::new("explorer")
                                    .arg(dir_for_btn.to_string_lossy().into_owned())
                                    .spawn();
                            })
                            .child("Open folder");
                        open_btn.into_any_element()
                    },
                )
                .into_any_element(),
            ],
        )
        .into_any_element()
    }

    fn about_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = self.theme();
        let _ = cx;
        let version = format!("FasTUBE v{}", env!("CARGO_PKG_VERSION"));
        let copy_btn = div()
            .id("set-copy-repo")
            .cursor_pointer()
            .h(px(36.))
            .px(px(14.))
            .flex()
            .items_center()
            .rounded(px(10.))
            .bg(rgba(0xFFFFFF14))
            .text_size(px(13.5))
            .text_color(t.fg())
            .hover(move |s| s.bg(rgba(0xFFFFFF22)))
            .child("Copy repository link");
        self.setting_card(
            "About",
            vec![
                self.setting_row(
                    "Version",
                    "FasTUBE for Windows, MIT. Built fresh in Rust with GPUI.",
                    div()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.fg())
                        .child(version)
                        .into_any_element(),
                )
                .into_any_element(),
                self.setting_row(
                    "Project",
                    "PixelAsh6/fastube2 on GitHub.",
                    copy_btn.into_any_element(),
                )
                .into_any_element(),
            ],
        )
        .into_any_element()
    }

    /// Playback tab: transition engine (moved from Sound per the settings plan).
    fn playback_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        use fastube_audio::Style;
        let t = self.theme();
        let tr = self.transition;
        let styles = [
            ("gapless", "Gapless", Style::Gapless),
            ("eq", "Equal-power", Style::EqualPower),
            ("lin", "Linear", Style::Linear),
            ("smart", "Smart fade", Style::SmartFade),
        ];
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(t.fg3())
                    .child("Settings > Playback"),
            )
            // transition style pills
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .text_color(t.fg())
                            .child("Transition"),
                    )
                    .children(
                        styles
                            .iter()
                            .enumerate()
                            .map(|(si, (id, label, style))| {
                                let (id, label, style) = (*id, *label, *style);
                                let _ = id;
                                let on = tr.style == style;
                                div()
                                    .id(ElementId::NamedInteger("tr-style".into(), si as u64))
                                    .cursor_pointer()
                                    .px(px(12.))
                                    .py(px(5.))
                                    .rounded(px(14.))
                                    .text_size(px(12.))
                                    .border_1()
                                    .border_color(t.line())
                                    .when(on, |s| {
                                        s.bg(t.accent_a())
                                            .text_color(rgb(0x101014))
                                            .font_weight(FontWeight::SEMIBOLD)
                                    })
                                    .when(!on, |s| s.bg(t.raised()).text_color(t.fg2()))
                                    .hover(move |s| s.bg(t.hover()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let mut next = this.transition;
                                        next.style = style;
                                        this.set_transition(next);
                                        this.toast(format!(
                                            "Transition: {label} (next track switch)"
                                        ));
                                        cx.notify();
                                    }))
                                    .child(label.to_string())
                            })
                            .collect::<Vec<_>>(),
                    ),
            )
            // crossfade length: 24 click segments of 0.5 s over 0-12 s
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(div().text_size(px(13.5)).text_color(t.fg()).child("Length"))
                    .child(
                        div()
                            .id("xfade-bar")
                            .w(px(240.))
                            .h(px(6.))
                            .rounded(px(3.))
                            .bg(rgba(0xFFFFFF22))
                            .relative()
                            .child(
                                div()
                                    .h_full()
                                    .rounded(px(3.))
                                    .bg(t.accent_a())
                                    .w(relative((tr.seconds / 12.0) as f32)),
                            )
                            .child(
                                div().absolute().inset_0().flex().children(
                                    (0..24)
                                        .map(|i| {
                                            div()
                                                .id(ElementId::NamedInteger("xfseg".into(), i))
                                                .flex_1()
                                                .h_full()
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let mut next = this.transition;
                                                    next.seconds = (i as f64 + 1.0) * 0.5;
                                                    this.set_transition(next);
                                                    cx.notify();
                                                }))
                                        })
                                        .collect::<Vec<_>>(),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(t.fg2())
                            .child(format!("{:.1} s", tr.seconds)),
                    ),
            )
            // smart switch toggle
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .text_color(t.fg())
                            .child("Smart switch"),
                    )
                    .child(
                        div()
                            .id("smartsw")
                            .cursor_pointer()
                            .px(px(12.))
                            .py(px(5.))
                            .rounded(px(14.))
                            .text_size(px(12.))
                            .border_1()
                            .border_color(t.line())
                            .when(tr.smart_switch, |s| {
                                s.bg(t.accent_a())
                                    .text_color(rgb(0x101014))
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .when(!tr.smart_switch, |s| s.bg(t.raised()).text_color(t.fg2()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let mut next = this.transition;
                                next.smart_switch = !next.smart_switch;
                                this.set_transition(next);
                                this.toast(if next.smart_switch {
                                    "Smart switch ON: fade starts where the music ends"
                                } else {
                                    "Smart switch OFF: fixed-length fades"
                                });
                                cx.notify();
                            }))
                            .child(if tr.smart_switch { "On" } else { "Off" }),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.fg3())
                            .child("Starts the fade at the audible end of the track"),
                    ),
            )
            // quick switch mirror (read-only)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .text_color(t.fg())
                            .child("Quick switch"),
                    )
                    .child(div().text_size(px(12.5)).text_color(t.fg2()).child(format!(
                        "A: {}    B: {}    (Shift+Down flips)",
                        self.device_pins[0].as_deref().unwrap_or("-"),
                        self.device_pins[1].as_deref().unwrap_or("-"),
                    ))),
            )
    }

    /// Sound tab: output devices + the quick-switch mirror.
    fn sound_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let outputs: Vec<(String, bool)> = self
            .audio
            .as_ref()
            .and_then(|e| e.output_devices().ok())
            .map(|list| list.into_iter().map(|d| (d.name, d.is_default)).collect())
            .unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(t.fg3())
                    .child("Settings > Sound"),
            )
            .child(
                div()
                    .text_size(px(13.5))
                    .text_color(t.fg())
                    .child("Output devices"),
            )
            .child(if outputs.is_empty() {
                div()
                    .text_size(px(13.))
                    .text_color(t.fg3())
                    .child("Launch with --file for audio (no engine this run).")
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(
                        outputs
                            .iter()
                            .enumerate()
                            .map(|(i, (name, is_default))| {
                                let name_click = name.clone();
                                div()
                                    .id(ElementId::NamedInteger("snddev".into(), i as u64))
                                    .cursor_pointer()
                                    .px(px(10.))
                                    .py(px(7.))
                                    .rounded(px(8.))
                                    .text_size(px(12.5))
                                    .text_color(t.fg2())
                                    .hover(move |s| s.bg(t.hover()).text_color(t.fg()))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let Some(eng) = this.audio.as_ref() else {
                                            this.toast("No audio engine");
                                            cx.notify();
                                            return;
                                        };
                                        match eng.switch_device_by_name(&name_click) {
                                            Ok(()) => this.toast(format!("Output: {name_click}")),
                                            Err(e) => this.toast(format!("Switch failed: {e}")),
                                        }
                                        cx.notify();
                                    }))
                                    .child(if *is_default {
                                        format!("{name}  (default)")
                                    } else {
                                        name.clone()
                                    })
                            })
                            .collect::<Vec<_>>(),
                    )
                    .into_any_element()
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .text_color(t.fg())
                            .child("Quick switch"),
                    )
                    .child(div().text_size(px(12.5)).text_color(t.fg2()).child(format!(
                        "A: {}    B: {}    (Shift+Down flips)",
                        self.device_pins[0].as_deref().unwrap_or("-"),
                        self.device_pins[1].as_deref().unwrap_or("-"),
                    ))),
            )
    }

    fn account_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let signed_in = self.signed_in;
        div().flex().flex_col().gap(px(12.))
            .child(div().text_size(px(13.)).text_color(t.fg3()).child("Settings > Account"))
            .child(
                div()
                    .rounded(px(12.))
                    .bg(t.raised())
                    .border_1()
                    .border_color(t.line())
                    .p(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        div().size(px(42.)).rounded_full().bg(rgb(0xA24DFF)).flex().items_center().justify_center()
                            .child(icon_png_user(t.fg())),
                    )
                    .child(
                        div().flex_1().min_w_0().flex().flex_col()
                            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(t.fg()).child(
                                if signed_in { "Signed in with Google" } else { "Sign in" },
                            ))
                            .child(
                                div().text_size(px(12.)).text_color(t.fg3()).child(
                                    if signed_in {
                                        "Your home feed, library and likes come from your YouTube account. The session cookie is stored encrypted in Windows Credential Manager."
                                    } else {
                                        "Your home feed, library and likes come from your YouTube account. The session cookie is stored encrypted in Windows Credential Manager; a sign-in window opens in a separate browser view."
                                    },
                                ),
                            ),
                    )
                    .child(
                        div()
                            .id(if signed_in { "btn-signout" } else { "btn-signin" })
                            .cursor_pointer()
                            .px(px(16.))
                            .py(px(8.))
                            .rounded(px(18.))
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(signed_in, |s| {
                                s.bg(t.surface())
                                    .border_1()
                                    .border_color(t.line())
                                    .text_color(t.fg2())
                                    .hover(move |s| s.bg(t.hover()).text_color(t.fg()))
                            })
                            .when(!signed_in, |s| {
                                s.bg(t.accent_a())
                                    .text_color(rgb(0x101014))
                                    .hover(|s| s.opacity(0.92))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.signed_in {
                                    this.sign_out();
                                } else {
                                    this.start_signin();
                                }
                                cx.notify();
                            }))
                            .child(if signed_in { "Sign out" } else { "Sign in with Google" }),
                    ),
            )
    }

    /// Shortcuts tab: the current key map (custom binds land with the settings
    /// deep-dive; these are the shipped defaults).
    fn shortcuts_settings(&mut self, _cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let binds: &[(&str, &str)] = &[
            ("Ctrl+K", "Command palette (paste a YouTube URL or search)"),
            ("Escape", "Close palette / overlays / fullscreen"),
            ("Shift+Down", "Flip between pinned outputs A/B (global)"),
            ("F", "Toggle fullscreen"),
            ("Q", "Toggle the fullscreen queue column"),
            ("Media keys", "Play/pause/next/prev via Windows SMTC"),
        ];
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(t.fg3())
                    .child("Settings > Shortcuts"),
            )
            .children(binds.iter().map(|(keys, desc)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .hover(move |s| s.bg(t.hover()))
                    .child(
                        div()
                            .w(px(120.))
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.accent_a())
                            .child(*keys),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.5))
                            .text_color(t.fg2())
                            .child(*desc),
                    )
            }))
    }

    /// Connections tab: Spotify session + playlist import (M7).
    fn connections_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let spotify_in = self.spotify_signed_in;
        let running = self.transfer_progress.is_some();
        let progress = self.transfer_progress.clone();
        let done = self.transfer_done.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(t.fg3())
                    .child("Settings > Connections"),
            )
            // Spotify session row
            .child(
                div()
                    .rounded(px(12.))
                    .bg(t.raised())
                    .border_1()
                    .border_color(t.line())
                    .p(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div().flex_1().min_w_0().flex().flex_col()
                            .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.fg()).child(
                                if spotify_in { "Spotify: session saved" } else { "Spotify" },
                            ))
                            .child(div().text_size(px(11.5)).text_color(t.fg3()).child(
                                "A sign-in window opens in a separate browser view; the sp_dc cookie goes into Windows Credential Manager and is used only to read your playlists here.",
                            )),
                    )
                    .child(
                        div()
                            .id("spotify-signin")
                            .cursor_pointer()
                            .px(px(14.))
                            .py(px(7.))
                            .rounded(px(16.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(spotify_in, |s| {
                                s.bg(t.surface()).border_1().border_color(t.line()).text_color(t.fg2())
                            })
                            .when(!spotify_in, |s| {
                                s.bg(t.accent_a()).text_color(rgb(0x101014))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.start_signin_flow(true);
                                cx.notify();
                            }))
                            .child(if spotify_in { "Reconnect" } else { "Sign in to Spotify" }),
                    ),
            )
            // import row
            .child(
                div()
                    .rounded(px(12.))
                    .bg(t.raised())
                    .border_1()
                    .border_color(t.line())
                    .p(px(14.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.fg())
                            .child("Transfer a Spotify playlist"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(34.))
                                    .rounded(px(17.))
                                    .bg(t.surface())
                                    .border_1()
                                    .border_color(t.line())
                                    .flex()
                                    .items_center()
                                    .px(px(12.))
                                    .child(
                                        gpui_kit::component::input::Input::new(&self.spotify_link)
                                            .appearance(false)
                                            .h_full()
                                            .flex_1(),
                                    ),
                            )
                            .child(
                                div()
                                    .id("transfer-start")
                                    .cursor_pointer()
                                    .px(px(16.))
                                    .py(px(8.))
                                    .rounded(px(18.))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .when(running, |s| {
                                        s.bg(t.surface()).border_1().border_color(t.line()).text_color(t.fg3())
                                    })
                                    .when(!running, |s| {
                                        s.bg(t.accent_a()).text_color(rgb(0x101014))
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.transfer_progress.is_none() {
                                            let link =
                                                this.spotify_link.read(cx).value().trim().to_string();
                                            if link.is_empty() {
                                                this.toast("Paste a playlist link first");
                                            } else {
                                                this.start_transfer(link);
                                            }
                                        }
                                        cx.notify();
                                    }))
                                    .child(if running { "Running..." } else { "Start transfer" }),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.fg3())
                            .child("Confident matches transfer; doubtful ones are skipped and reported. The playlist is created private."),
                    )
                    .when_some(progress, |el, (i, total, m, d, n, current)| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(t.fg2())
                                        .child(format!(
                                            "{}/{} - searched   {m} matched   {d} doubtful   {n} not found",
                                            if total > 0 { i + 1 } else { 0 },
                                            total
                                        )),
                                )
                                .child(
                                    div()
                                        .h(px(5.))
                                        .rounded(px(3.))
                                        .bg(rgba(0xFFFFFF22))
                                        .relative()
                                        .child(
                                            div()
                                                .h_full()
                                                .rounded(px(3.))
                                                .bg(t.accent_a())
                                                .w(relative(if total > 0 {
                                                    ((i + 1) as f32 / total as f32).min(1.0)
                                                } else {
                                                    0.0
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(t.fg3())
                                        .truncate()
                                        .child(format!("Now: {current}")),
                                )
                                .child(
                                    div()
                                        .id("transfer-cancel")
                                        .cursor_pointer()
                                        .text_size(px(12.))
                                        .text_color(t.fg2())
                                        .hover(move |s| s.text_color(t.fg()))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.cancel_transfer();
                                            cx.notify();
                                        }))
                                        .child("Cancel"),
                                ),
                        )
                    })
                    .when_some(done, |el, done_text| {
                        el.child(
                            div()
                                .text_size(px(12.5))
                                .text_color(t.fg2())
                                .child(format!("Imported: {done_text}")),
                        )
                    }),
            )
            // Discord Rich Presence row
            .child(
                div()
                    .rounded(px(12.))
                    .bg(t.raised())
                    .border_1()
                    .border_color(t.line())
                    .p(px(14.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.fg())
                            .child("Discord Rich Presence"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.fg3())
                            .child("Needs a Discord application client id (create one at discord.com/developers). Presence shows title, artist and timestamps while playing."),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(32.))
                                    .rounded(px(16.))
                                    .bg(t.surface())
                                    .border_1()
                                    .border_color(t.line())
                                    .flex()
                                    .items_center()
                                    .px(px(12.))
                                    .child(
                                        gpui_kit::component::input::Input::new(&self.discord_id_input)
                                            .appearance(false)
                                            .h_full()
                                            .flex_1(),
                                    ),
                            )
                            .child(
                                div()
                                    .id("discord-save")
                                    .cursor_pointer()
                                    .px(px(14.))
                                    .py(px(7.))
                                    .rounded(px(16.))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .bg(t.accent_a())
                                    .text_color(rgb(0x101014))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let id = this.discord_id_input.read(cx).value().trim().to_string();
                                        let mut settings = fastube_core::Settings::load();
                                        settings.discord_client_id = id.clone();
                                        settings.discord_enabled = !id.is_empty();
                                        let _ = settings.save();
                                        // Recreate the worker (old one exits when its sender drops).
                                        this.rpc_tx = if settings.discord_enabled {
                                            fastube_core::rich_presence::start_worker(id).ok()
                                        } else {
                                            None
                                        };
                                        this.toast(if settings.discord_enabled {
                                            "Discord presence on"
                                        } else {
                                            "Discord presence off"
                                        });
                                        cx.notify();
                                    }))
                                    .child("Save"),
                            ),
                    ),
            )
            // Last.fm row
            .child(
                div()
                    .rounded(px(12.))
                    .bg(t.raised())
                    .border_1()
                    .border_color(t.line())
                    .p(px(14.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.fg())
                            .child("Last.fm scrobbling"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.fg3())
                            .child("API key + shared secret from your last.fm/api account. Scrobbles go out when a track ends; now-playing updates on track change."),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(32.))
                                    .rounded(px(16.))
                                    .bg(t.surface())
                                    .border_1()
                                    .border_color(t.line())
                                    .flex()
                                    .items_center()
                                    .px(px(12.))
                                    .child(
                                        gpui_kit::component::input::Input::new(&self.lastfm_key_input)
                                            .appearance(false)
                                            .h_full()
                                            .flex_1(),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(32.))
                                    .rounded(px(16.))
                                    .bg(t.surface())
                                    .border_1()
                                    .border_color(t.line())
                                    .flex()
                                    .items_center()
                                    .px(px(12.))
                                    .child(
                                        gpui_kit::component::input::Input::new(&self.lastfm_secret_input)
                                            .appearance(false)
                                            .h_full()
                                            .flex_1(),
                                    ),
                            )
                            .child(
                                div()
                                    .id("lastfm-save")
                                    .cursor_pointer()
                                    .px(px(14.))
                                    .py(px(7.))
                                    .rounded(px(16.))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .bg(t.accent_a())
                                    .text_color(rgb(0x101014))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let key = this.lastfm_key_input.read(cx).value().trim().to_string();
                                        let secret = this.lastfm_secret_input.read(cx).value().trim().to_string();
                                        let mut settings = fastube_core::Settings::load();
                                        settings.lastfm_api_key = key.clone();
                                        settings.lastfm_api_secret = secret.clone();
                                        settings.lastfm_enabled = !key.is_empty() && !secret.is_empty();
                                        let _ = settings.save();
                                        this.scrobble_creds = if settings.lastfm_enabled {
                                            Some(fastube_core::lastfm::Credentials {
                                                api_key: key,
                                                api_secret: secret,
                                            })
                                        } else {
                                            None
                                        };
                                        this.toast(if settings.lastfm_enabled {
                                            "Last.fm scrobbling on"
                                        } else {
                                            "Last.fm scrobbling off"
                                        });
                                        cx.notify();
                                    }))
                                    .child("Save"),
                            ),
                    ),
            )
    }

    fn appearance_settings(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let dark_on = self.mode == crate::theme::ThemeMode::Dark;
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(t.fg3())
                    .child("Settings > Appearance"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(div().text_size(px(13.5)).text_color(t.fg()).child("Theme"))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(theme_pill("dark", "Dark", dark_on, t, cx))
                            .child(theme_pill("light", "Light", !dark_on, t, cx)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(div().text_size(px(13.5)).text_color(t.fg()).child("Accent"))
                    .child(
                        div()
                            .id("accent-next")
                            .cursor_pointer()
                            .px(px(14.))
                            .py(px(6.))
                            .rounded(px(16.))
                            .bg(t.raised())
                            .border_1()
                            .border_color(t.line())
                            .text_size(px(12.5))
                            .text_color(t.fg2())
                            .hover(move |s| s.bg(t.hover()).text_color(t.fg()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cycle_accent();
                                cx.notify();
                            }))
                            .child(format!("Next (now: {})", self.accent.name())),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.fg3())
                            .child("Sampled from the playing album art; brand purple fallback."),
                    ),
            )
    }

    pub fn devices_popup(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme();
        // Real outputs from the engine (name, is_default). M8 adds the remote devices.
        let outputs: Vec<(String, bool)> = self
            .audio
            .as_ref()
            .and_then(|e| e.output_devices().ok())
            .map(|list| list.into_iter().map(|d| (d.name, d.is_default)).collect())
            .unwrap_or_default();
        let pins = self.device_pins.clone();
        div()
            .absolute()
            .right_0()
            .bottom(px(96.))
            .mr(px(10.))
            .w(px(320.))
            .rounded(px(14.))
            .bg(t.raised())
            .border_1()
            .border_color(t.line())
            .p(px(6.))
            .child(
                div()
                    .px(px(12.))
                    .pt(px(10.))
                    .pb(px(4.))
                    .text_size(px(10.5))
                    .text_color(t.fg3())
                    .child("THIS COMPUTER"),
            )
            .children(
                outputs
                    .iter()
                    .enumerate()
                    .map(|(i, (name, is_default))| {
                        let name_click = name.clone();
                        let name_pin = name.clone();
                        let is_default = *is_default;
                        let on = cx.listener(move |this, _, _, cx| {
                            let Some(eng) = this.audio.as_ref() else {
                                this.toast("No audio engine available");
                                cx.notify();
                                return;
                            };
                            match eng.switch_device_by_name(&name_click) {
                                Ok(()) => this.toast(format!("Output: {name_click}")),
                                Err(e) => this.toast(format!("Switch failed: {e}")),
                            }
                            cx.notify();
                        });
                        let right =
                            cx.listener(move |this, _: &gpui::MouseDownEvent, window, cx| {
                                let pos = window.mouse_position();
                                let px_x = f32::from(pos.x);
                                let px_y = f32::from(pos.y);
                                let name = name_pin.clone();
                                let pinned_a =
                                    this.device_pins[0].as_deref() == Some(name.as_str());
                                let pinned_b =
                                    this.device_pins[1].as_deref() == Some(name.as_str());
                                this.open_menu(
                                    px_x,
                                    px_y,
                                    vec![
                                        crate::appview::MenuItem {
                                            label: if pinned_a {
                                                "Unpin A".into()
                                            } else {
                                                "Pin as A".into()
                                            },
                                            icon: "grip",
                                            action: crate::appview::MenuAction::PinOutput {
                                                name: name.clone(),
                                                slot: 0,
                                                clear: pinned_a,
                                            },
                                        },
                                        crate::appview::MenuItem {
                                            label: if pinned_b {
                                                "Unpin B".into()
                                            } else {
                                                "Pin as B".into()
                                            },
                                            icon: "grip",
                                            action: crate::appview::MenuAction::PinOutput {
                                                name: name.clone(),
                                                slot: 1,
                                                clear: pinned_b,
                                            },
                                        },
                                    ],
                                );
                                cx.notify();
                            });
                        device_row(
                            i,
                            ElementId::NamedInteger("dev".into(), i as u64),
                            name.clone(),
                            is_default,
                            "devices",
                            &pins,
                            t.fg2(),
                            t.hover(),
                            t.accent_a(),
                            Box::new(on),
                            Box::new(right),
                        )
                    })
                    .collect::<Vec<_>>(),
            )
            .child(div().mx(px(8.)).my(px(4.)).h(px(1.)).bg(t.line()))
            .child(
                div()
                    .p(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .id("party-start")
                            .cursor_pointer()
                            .h(px(34.))
                            .rounded(px(17.))
                            .bg(t.accent_a())
                            .text_color(rgb(0x101014))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(12.5))
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|s| s.opacity(0.92))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.start_party();
                                this.party_open = true;
                                cx.notify();
                            }))
                            .child("Start party"),
                    )
                    // Join row: paste an invite id to join someone's party in-sync.
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(8.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(30.))
                                    .rounded(px(15.))
                                    .bg(t.surface())
                                    .border_1()
                                    .border_color(t.line())
                                    .flex()
                                    .items_center()
                                    .px(px(10.))
                                    .child(
                                        gpui_kit::component::input::Input::new(&self.invite_input)
                                            .appearance(false)
                                            .h_full()
                                            .flex_1(),
                                    ),
                            )
                            .child(
                                div()
                                    .id("join-party")
                                    .cursor_pointer()
                                    .px(px(12.))
                                    .py(px(6.))
                                    .rounded(px(15.))
                                    .text_size(px(11.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .when(self.guest.is_some(), |s| {
                                        s.bg(t.surface())
                                            .border_1()
                                            .border_color(t.line())
                                            .text_color(t.fg2())
                                    })
                                    .when(self.guest.is_none(), |s| {
                                        s.bg(t.accent_a()).text_color(rgb(0x101014))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.guest.is_some() {
                                            this.leave_party();
                                        } else {
                                            this.join_party(cx);
                                        }
                                        cx.notify();
                                    }))
                                    .child(if self.guest.is_some() {
                                        "Leave"
                                    } else {
                                        "Join"
                                    }),
                            ),
                    )
                    .when(self.party_open, |s| {
                        let (room_label, url_label) = match self.remote.as_ref() {
                            Some(handle) => (
                                self.party_room_code.clone().unwrap_or_default(),
                                format!("{}#{}", handle.url, handle.token),
                            ),
                            None => (
                                "...".to_string(),
                                "starting the local server...".to_string(),
                            ),
                        };
                        s.child(
                            div().flex().flex_col().gap(px(8.)).child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .when_some(
                                        self.remote
                                            .as_ref()
                                            .map(|h| qr_code(h.url.clone(), h.token.clone())),
                                        |row, qr| row.child(qr),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.))
                                            .child(
                                                div()
                                                    .font_family("Figtree")
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_size(px(18.))
                                                    .text_color(t.accent_a())
                                                    .child(room_label),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .text_color(t.fg3())
                                                    .truncate()
                                                    .child(url_label.clone()),
                                            )
                                            .when(self.remote.is_some(), |row| {
                                                row.child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .text_color(t.fg3())
                                                        .child("scan the QR on the same Wi-Fi"),
                                                )
                                            }),
                                    ),
                            ),
                        )
                    }),
            )
    }

    pub fn toasts(&self) -> impl IntoElement {
        let t = self.theme();
        let alive: Vec<String> = self
            .toasts
            .iter()
            .filter(|t| t.at.elapsed().as_secs_f64() < 2.4)
            .map(|t| t.text.clone())
            .collect();
        div()
            .absolute()
            .bottom(px(100.))
            .left_0()
            .right_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .children(
                alive
                    .into_iter()
                    .map(|text| {
                        div()
                            .px(px(18.))
                            .py(px(9.))
                            .rounded(px(18.))
                            .bg(t.raised())
                            .border_1()
                            .border_color(t.line())
                            .text_size(px(12.5))
                            .text_color(t.fg())
                            .child(text)
                    })
                    .collect::<Vec<_>>(),
            )
    }
}

type OnClick = Box<dyn Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static>;
type OnRightClick = Box<dyn Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static>;

#[allow(clippy::too_many_arguments)]
fn device_row(
    _row_index: usize,
    id: ElementId,
    name: String,
    is_default: bool,
    icn: &'static str,
    pins: &[Option<String>; 2],
    fg: gpui::Rgba,
    hover: gpui::Rgba,
    accent: gpui::Rgba,
    on_click: OnClick,
    on_right_click: OnRightClick,
) -> impl IntoElement {
    let pin_tag = if pins[0].as_deref() == Some(name.as_str()) {
        "A"
    } else if pins[1].as_deref() == Some(name.as_str()) {
        "B"
    } else {
        ""
    };
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .h(px(34.))
        .rounded(px(8.))
        .text_size(px(14.))
        .when(is_default, |s| {
            s.font_weight(FontWeight::SEMIBOLD)
                .bg(gpui::rgba(0xFFFFFF0D))
        })
        .text_color(fg)
        .hover(move |s| s.bg(hover))
        .on_click(on_click)
        .on_mouse_down(gpui::MouseButton::Right, on_right_click)
        .child(svg_icon(icn, 15., fg))
        .child(div().min_w_0().flex_1().truncate().child(if is_default {
            format!("{name}  (default)")
        } else {
            name.clone()
        }))
        .when(!pin_tag.is_empty(), |s| {
            s.child(
                div()
                    .text_color(accent)
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(pin_tag),
            )
        })
        .when(is_default, |s| s.child(svg_icon("check", 15., accent)))
}

fn theme_pill(
    id: &'static str,
    label: &'static str,
    on: bool,
    t: crate::theme::Theme,
    cx: &mut Context<AppView>,
) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .px(px(14.))
        .py(px(6.))
        .rounded(px(16.))
        .text_size(px(12.5))
        .border_1()
        .border_color(t.line())
        .when(on, |s| {
            s.bg(t.accent_a())
                .text_color(rgb(0x101014))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!on, |s| s.bg(t.raised()).text_color(t.fg2()))
        .hover(move |s| s.bg(t.hover()))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.set_mode(
                if label == "Dark" {
                    crate::theme::ThemeMode::Dark
                } else {
                    crate::theme::ThemeMode::Light
                },
                cx,
            );
            cx.notify();
        }))
        .child(label)
}

fn qr_code(url: String, token: String) -> impl IntoElement {
    let payload = format!("{url}#{token}");
    let qr = match fast_qr::QRBuilder::new(payload).build() {
        Ok(qr) => qr,
        Err(_) => return div().size(px(72.)).child(""),
    };
    let size = qr.size;
    let grid: Vec<bool> = (0..size * size).map(|i| qr.data[i].value()).collect();
    // draw cells as a grid of dark squares on white
    let cell = 72.0 / size as f32;
    let mut dark = div().relative().size(px(72.)).bg(rgba(0xFFFFFFFF));
    for y in 0..size {
        for x in 0..size {
            if grid[y * size + x] {
                let px_x = x as f32 * cell;
                let px_y = y as f32 * cell;
                dark = dark.child(
                    div()
                        .absolute()
                        .left(px(px_x))
                        .top(px(px_y))
                        .size(px(cell.ceil()))
                        .bg(rgb(0x111111)),
                );
            }
        }
    }
    dark
}

fn svg_icon(name: &str, size: f32, color: gpui::Rgba) -> impl IntoElement {
    gpui::svg()
        .path(icon(name))
        .text_color(color)
        .size(px(size))
}

fn icon_png_user(color: gpui::Rgba) -> impl IntoElement {
    svg_icon("user", 20., color)
}
