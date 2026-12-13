// Pages: Home, Explore, Library, Playlist. Wireframe fixture data only (M3/M4 add the real
// catalog); the playlist table is virtualized. Listeners are built at call sites so helper
// fns stay 'static.

use crate::appview::AppView;
use crate::state::{MOODS, Route, tracks};
use gpui::prelude::*;
use gpui::{
    Context, ElementId, FontWeight, IntoElement, Styled, Window, div, px, rgb, rgba, uniform_list,
};

type OnClick = Box<dyn Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static>;

fn art_swatch(art: u32, size: f32, radius: f32) -> impl IntoElement {
    div()
        .w(px(size))
        .h(px(size))
        .flex_none()
        .rounded(px(radius))
        .bg(rgb(art))
}

impl AppView {
    pub fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.route() {
            Route::Home => self.home(window, cx).into_any_element(),
            Route::Explore => self.explore(window, cx).into_any_element(),
            Route::Library => self.library(window, cx).into_any_element(),
            Route::Playlist => self.playlist(window, cx).into_any_element(),
            Route::Search => self.search_results_page(cx).into_any_element(),
        }
    }

    /// Live YouTube Music results from the palette search action.
    fn search_results_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let rows = self.search_results.take().unwrap_or_default();
        div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(self.section_title("Search results"))
            .when(rows.is_empty(), |s| {
                s.child(
                    div()
                        .text_size(px(13.))
                        .text_color(t.fg3())
                        .child("No results yet - search from Ctrl+K."),
                )
            })
            .children(
                rows.into_iter()
                    .enumerate()
                    .map(|(i, (meta, cover_bytes))| {
                        if let Some(bytes) = cover_bytes
                            && let Some(url) = meta.cover_url.as_deref()
                        {
                            self.art.store_url_bytes(url, &bytes);
                        }
                        let id = meta.id.clone();
                        div()
                            .id(gpui::ElementId::NamedInteger("srow".into(), i as u64))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .px(px(8.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .hover(move |s| s.bg(rgba(0xFFFFFF1A)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.play_url(id.clone());
                                cx.notify();
                            }))
                            .child(
                                match meta
                                    .cover_url
                                    .as_deref()
                                    .and_then(|u| self.art.get_by_key(u))
                                {
                                    Some(img) => gpui::img(crate::art::source(img))
                                        .size(px(44.))
                                        .rounded(px(6.))
                                        .overflow_hidden()
                                        .into_any_element(),
                                    None => div()
                                        .size(px(44.))
                                        .rounded(px(6.))
                                        .bg(rgb(0x0F3B52))
                                        .into_any_element(),
                                },
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.fg())
                                            .truncate()
                                            .child(meta.title.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(t.fg2())
                                            .truncate()
                                            .child(meta.artist.clone()),
                                    ),
                            )
                    }),
            )
    }

    fn section_title(&self, label: &'static str) -> impl IntoElement {
        let t = self.theme();
        div()
            .font_family("Figtree")
            .font_weight(FontWeight::BOLD)
            .text_size(px(20.))
            .text_color(t.fg())
            .child(label)
    }

    fn mood_chip(&self, label: &'static str, on: OnClick) -> impl IntoElement {
        let t = self.theme();
        div()
            .id(ElementId::NamedInteger("chip".into(), label.len() as u64))
            .cursor_pointer()
            .px(px(14.))
            .py(px(6.))
            .rounded(px(16.))
            .text_size(px(12.5))
            .text_color(t.fg2())
            .bg(t.surface())
            .border_1()
            .border_color(t.line())
            .hover(move |s| s.bg(t.hover()).text_color(t.fg()))
            .on_click(on)
            .child(label)
    }

    fn card(&self, i: usize, title: &'static str, sub: String, on: OnClick) -> impl IntoElement {
        let t = self.theme();
        let art = [
            0x111111u32,
            0x6d1a1a,
            0x4d3800,
            0x1d4e89,
            0x2b1a4d,
            0x0b3d3b,
            0x1a3a1a,
            0x560a0a,
        ][i % 8];
        div()
            .id(ElementId::NamedInteger("card".into(), i as u64))
            .cursor_pointer()
            .flex_none()
            .w(px(164.))
            .items_start()
            .on_click(on)
            .child(
                div()
                    .size(px(164.))
                    .rounded(px(10.))
                    .bg(rgb(art))
                    .hover(|s| s.opacity(0.88)),
            )
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(13.))
                    .text_color(t.fg())
                    .truncate()
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(t.fg3())
                    .truncate()
                    .child(sub),
            )
    }

    pub fn home(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div().flex().flex_wrap().gap(px(8.)).children(
                    MOODS
                        .iter()
                        .map(|m| {
                            let on = cx.listener(move |this, _, _, cx| {
                                this.toast(format!("{} mood: comes with recommendations (M3)", m));
                                cx.notify();
                            });
                            self.mood_chip(m, Box::new(on))
                        })
                        .collect::<Vec<_>>(),
                ),
            )
            .child(match self.home_feed.as_ref() {
                Some(sections) if !sections.is_empty() => self.feed_sections(cx).into_any_element(),
                _ => div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(self.section_title("All time most listened"))
                    .child(self.local_tile_row(0, 5, cx))
                    .child(self.section_title("Discover mix"))
                    .child(self.local_tile_row(5, 10, cx))
                    .into_any_element(),
            })
    }

    /// Real home feed: one wrapped tile row per carousel section from WEB_REMIX.
    fn feed_sections(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let sections = self.home_feed.clone().unwrap_or_default();
        let mut rows = Vec::new();
        for (title, items) in &sections {
            rows.push(self.feed_section_row(title, items, cx));
        }
        div().flex().flex_col().gap(px(14.)).children(rows)
    }

    fn feed_section_row(
        &self,
        title: &str,
        items: &[crate::appview::FeedItem],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut tiles = Vec::new();
        for (i, (meta, _)) in items.iter().enumerate() {
            tiles.push(self.feed_tile(meta, i, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(self.section_title_box(title))
            .child(div().flex().flex_wrap().gap(px(12.)).children(tiles))
    }

    fn feed_tile(
        &self,
        meta: &fastube_core::TrackMeta,
        i: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme();
        let id = meta.id.clone();
        let pid = meta.playlist_id.clone();
        let title = meta.title.clone();
        let artist = meta.artist.clone();
        let art = meta
            .cover_url
            .as_deref()
            .and_then(|u| self.art.get_by_key(u));
        let on = cx.listener(move |this, _, _, cx| {
            if let Some(pid) = &pid {
                this.toast(format!("Playlist pages land later this milestone ({pid})"));
            } else if id.is_empty() {
                this.toast("Not playable");
            } else {
                this.play_url(id.clone());
            }
            cx.notify();
        });
        div()
            .id(gpui::ElementId::NamedInteger("feed".into(), i as u64))
            .cursor_pointer()
            .w(px(180.))
            .rounded(px(10.))
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .hover(move |s| s.bg(rgba(0xFFFFFF14)))
            .on_click(on)
            .child(match art {
                Some(img) => gpui::img(crate::art::source(img))
                    .w_full()
                    .aspect_ratio(1.0)
                    .rounded(px(8.))
                    .overflow_hidden()
                    .into_any_element(),
                None => div()
                    .w_full()
                    .aspect_ratio(1.0)
                    .rounded(px(8.))
                    .bg(rgb(0x0F3B52))
                    .into_any_element(),
            })
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.fg())
                    .truncate()
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(t.fg2())
                    .truncate()
                    .child(artist),
            )
    }

    fn section_title_box(&self, label: &str) -> impl IntoElement {
        let t = self.theme();
        div()
            .font_family("Figtree")
            .font_weight(FontWeight::BOLD)
            .text_size(px(20.))
            .text_color(t.fg())
            .child(label.to_string())
    }

    /// One row of 5 tiles built from the local --file playlist (real names + embedded art).
    fn local_tile_row(&self, start: usize, end: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let len = self.audio_playlist.len();
        div()
            .flex()
            .flex_wrap()
            .gap(px(12.))
            .children((start..end).map(|slot| {
                let slot = if len == 0 { slot } else { slot % len };
                let (title, artist) = match self.audio_playlist.get(slot) {
                    Some(p) => {
                        let stem = p
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        match stem.split_once(" - ") {
                            Some((artist, title)) => {
                                (title.trim().to_string(), artist.trim().to_string())
                            }
                            None => (stem, String::new()),
                        }
                    }
                    None => ("Empty slot".to_string(), String::new()),
                };
                let art = self.audio_playlist.get(slot).and_then(|p| self.art.get(p));
                let on = cx.listener(move |this, _, _, cx| {
                    this.play_local_slot(slot);
                    cx.notify();
                });
                div()
                    .id(gpui::ElementId::NamedInteger("tile".into(), slot as u64))
                    .cursor_pointer()
                    .w(px(180.))
                    .rounded(px(10.))
                    .p(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .hover(move |s| s.bg(rgba(0xFFFFFF14)))
                    .on_click(on)
                    .child(match art {
                        Some(img) => gpui::img(crate::art::source(img))
                            .w_full()
                            .aspect_ratio(1.0)
                            .rounded(px(8.))
                            .overflow_hidden()
                            .into_any_element(),
                        None => div()
                            .w_full()
                            .aspect_ratio(1.0)
                            .rounded(px(8.))
                            .bg(rgb(0x0F3B52))
                            .into_any_element(),
                    })
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.fg())
                            .truncate()
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(t.fg2())
                            .truncate()
                            .child(artist),
                    )
            }))
    }

    pub fn explore(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(self.section_title("New releases"))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(t.fg3())
                    .child("Charts, new releases and moods land in M4 with the catalog."),
            )
            .child(self.section_title("Charts"))
            .child(
                div().flex().flex_wrap().gap(px(6.)).children(
                    MOODS
                        .iter()
                        .map(|m| {
                            let on = cx.listener(move |this, _, _, cx| {
                                this.toast(format!("{} mood: comes with recommendations (M3)", m));
                                cx.notify();
                            });
                            self.mood_chip(m, Box::new(on))
                        })
                        .collect::<Vec<_>>(),
                ),
            )
    }

    pub fn library(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let tabs = [
            "Playlists",
            "Liked songs",
            "Albums",
            "Artists",
            "History",
            "Downloads",
        ];
        div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div().flex().flex_wrap().gap(px(8.)).children(
                    tabs.iter()
                        .enumerate()
                        .map(|(i, tab)| {
                            let tab = *tab;
                            let on = cx.listener(move |this, _, _, cx| {
                                this.toast(format!("{}: filled in M4", tab));
                                cx.notify();
                            });
                            let on_tab = i == 0;
                            div()
                                .id(ElementId::NamedInteger("libtab".into(), i as u64))
                                .cursor_pointer()
                                .px(px(14.))
                                .py(px(6.))
                                .rounded(px(16.))
                                .text_size(px(12.5))
                                .when(on_tab, |s| s.bg(t.hover()).text_color(t.fg()))
                                .when(!on_tab, |s| s.bg(t.surface()).text_color(t.fg2()))
                                .border_1()
                                .border_color(t.line())
                                .hover(move |s| s.bg(t.hover()))
                                .on_click(on)
                                .child(tab)
                        })
                        .collect::<Vec<_>>(),
                ),
            )
            .child(
                div().flex().flex_wrap().gap(px(14.)).children(
                    crate::state::playlists()
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            let on = cx.listener(|this, _, _, cx| {
                                this.navigate(Route::Playlist);
                                cx.notify();
                            });
                            self.card(i, p.name, format!("{} - {}", p.owner, p.meta), Box::new(on))
                        })
                        .collect::<Vec<_>>(),
                ),
            )
    }

    pub fn playlist(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let filter = self.filter.read(cx).value().to_lowercase();
        let rows: Vec<(usize, crate::state::Track)> = tracks()
            .iter()
            .enumerate()
            .filter(|(_, tr)| {
                filter.is_empty()
                    || tr.title.to_lowercase().contains(&filter)
                    || tr.artist.to_lowercase().contains(&filter)
            })
            .map(|(i, tr)| (i, tr.clone()))
            .collect();

        div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_end()
                    .gap(px(22.))
                    .child(art_swatch(0x6d1a1a, 180., 10.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(t.fg2())
                                    .child("PLAYLIST"),
                            )
                            .child(
                                div()
                                    .font_family("Figtree")
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(32.))
                                    .text_color(t.fg())
                                    .child("Ash | Metal & Breakcore"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(t.fg2())
                                    .child("PixelAsh - 2 saves - 1,742 songs, 123 hr 0 min"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .id("pl-play")
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .h(px(40.))
                            .px(px(22.))
                            .rounded(px(20.))
                            .bg(t.accent_a())
                            .text_color(rgb(0x101014))
                            .font_weight(FontWeight::BOLD)
                            .hover(|s| s.opacity(0.92))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toast("Playing playlist (M2 wires audio)");
                                cx.notify();
                            }))
                            .child("Play"),
                    )
                    .child(
                        div()
                            .id("pl-shuffle")
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .h(px(34.))
                            .px(px(14.))
                            .rounded(px(17.))
                            .bg(t.surface())
                            .border_1()
                            .border_color(t.line())
                            .text_size(px(12.5))
                            .text_color(t.fg2())
                            .hover(move |s| s.bg(t.hover()).text_color(t.fg()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toast("Shuffle play (M2)");
                                cx.notify();
                            }))
                            .child("Shuffle"),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .h(px(34.))
                            .px(px(14.))
                            .flex()
                            .items_center()
                            .rounded(px(17.))
                            .bg(t.surface())
                            .border_1()
                            .border_color(t.line())
                            .text_size(px(12.5))
                            .text_color(t.fg3())
                            .child("Sort: Title"),
                    )
                    .child(
                        div()
                            .h(px(34.))
                            .min_w(px(180.))
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .px(px(14.))
                            .rounded(px(17.))
                            .bg(t.surface())
                            .border_1()
                            .border_color(t.line())
                            .child(
                                gpui_kit::component::input::Input::new(&self.filter)
                                    .h_full()
                                    .flex_1(),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .px(px(10.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(t.line())
                    .text_size(px(11.))
                    .text_color(t.fg3())
                    .child(div().w(px(30.)).child("#"))
                    .child(div().flex_1().min_w_0().child("TITLE"))
                    .child(div().w(px(200.)).child("ALBUM"))
                    .child(div().w(px(110.)).child("DATE ADDED"))
                    .child(div().w(px(50.)).text_right().child("LEN")),
            )
            .child(
                div().flex_1().min_h_0().child(
                    uniform_list("tracks", rows.len(), {
                        move |range, _window, _cx| {
                            rows[range.clone()]
                                .iter()
                                .map(|(i, tr)| track_row(*i, tr.clone()))
                                .collect::<Vec<_>>()
                        }
                    })
                    .h_full(),
                ),
            )
    }
}

fn track_row(i: usize, tr: crate::state::Track) -> impl IntoElement {
    div()
        .id(ElementId::NamedInteger("tr".into(), i as u64))
        .flex()
        .flex_row()
        .items_center()
        .px(px(10.))
        .py(px(6.))
        .rounded(px(6.))
        .hover(move |s| s.bg(gpui::rgba(0xFFFFFF12)))
        .child(
            div()
                .w(px(30.))
                .text_size(px(12.))
                .text_color(rgba(0x8A8390FF))
                .child(format!("{}", i + 1)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(art_swatch(tr.art, 36., 6.))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .truncate()
                                        .child(tr.title),
                                )
                                .when(tr.explicit, |s| {
                                    s.child(
                                        div()
                                            .px(px(3.))
                                            .text_size(px(9.))
                                            .rounded(px(3.))
                                            .border_1()
                                            .border_color(rgba(0x8A8390FF))
                                            .text_color(rgba(0x8A8390FF))
                                            .child("E"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(rgba(0x8A8390FF))
                                .truncate()
                                .child(tr.artist),
                        ),
                ),
        )
        .child(
            div()
                .w(px(200.))
                .text_size(px(12.))
                .text_color(rgba(0xB9B2BFFF))
                .truncate()
                .child(tr.album),
        )
        .child(
            div()
                .w(px(110.))
                .text_size(px(12.))
                .text_color(rgba(0xB9B2BFFF))
                .child(tr.date),
        )
        .child(
            div()
                .w(px(50.))
                .text_size(px(12.))
                .text_color(rgba(0xB9B2BFFF))
                .text_right()
                .child(tr.dur),
        )
        .child(
            div()
                .w(px(30.))
                .text_right()
                .text_color(rgba(0x8A8390FF))
                .child(":"),
        )
}
