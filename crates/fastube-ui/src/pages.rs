// Pages: Home (real feed), Explore, Library, Playlist (real browse), Search. Listeners
// are built at call sites so helper fns stay 'static.

use crate::appview::{AppView, SortMode};
use crate::state::{MOODS, Route};
use crate::views::ic;
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, ElementId, FontWeight, IntoElement, Styled, Window, div, px, rgb, rgba,
    uniform_list,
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
            Route::Playlist(id) => self.playlist(id, window, cx).into_any_element(),
            Route::Search => self.search_results_page(cx).into_any_element(),
            Route::Review => self.review_page(window, cx).into_any_element(),
        }
    }

    /// Live YouTube Music results from the palette search action.
    fn search_results_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let rows = self.search_results.clone().unwrap_or_default();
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
                        let meta_for_play = meta.clone();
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
                                this.play_from_meta(&meta_for_play);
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

    fn mood_chip(&self, index: usize, label: String, on: OnClick) -> impl IntoElement {
        let t = self.theme();
        div()
            .id(ElementId::NamedInteger("chip".into(), index as u64))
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

    pub fn home(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chips: Vec<gpui::AnyElement> = if self.home_chips.is_empty() {
            MOODS
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    let mood = m.to_string();
                    let on = cx.listener(move |this, _, _, cx| {
                        this.search_youtube(mood.clone());
                        cx.notify();
                    });
                    self.mood_chip(i, m.to_string(), Box::new(on))
                        .into_any_element()
                })
                .collect()
        } else {
            self.home_chips
                .iter()
                .enumerate()
                .map(|(i, chip)| {
                    let label = chip.label.clone();
                    let params = chip.params.clone();
                    let selected = chip.selected;
                    let on = cx.listener(move |this, _, _, cx| {
                        if selected {
                            this.fetch_home_feed_params(None);
                        } else {
                            this.fetch_home_feed_params(Some(params.clone()));
                        }
                        cx.notify();
                    });
                    self.mood_chip(i, label, Box::new(on)).into_any_element()
                })
                .collect()
        };
        div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().flex().flex_wrap().gap(px(8.)).children(chips))
            .child({
                let sections = self.home_feed.clone().unwrap_or_default();
                if !sections.is_empty() {
                    self.feed_sections_from(&sections, cx).into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(self.section_title("All time most listened"))
                        .child(self.local_tile_row(0, 5, cx))
                        .child(self.section_title("Discover mix"))
                        .child(self.local_tile_row(5, 10, cx))
                        .into_any_element()
                }
            })
    }

    /// Section list renderer: Cards shelves become single-row carousels with arrows,
    /// Rows shelves become 4-column compact grids (ytm-rs layout rules).
    fn feed_sections_from(
        &mut self,
        sections: &[crate::appview::FeedSection],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut rows = Vec::new();
        for section in sections {
            rows.push(self.feed_section_row(section, cx));
        }
        div().flex().flex_col().gap(px(26.)).children(rows)
    }

    fn feed_section_row(
        &mut self,
        section: &crate::appview::FeedSection,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme();
        // header: strapline above the 24px title; arrows on Cards shelves
        let mut header = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .when_some(section.strapline.clone(), |col, strap| {
                col.child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.fg3())
                        .child(strap.to_uppercase()),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(self.section_title_box(&section.title)),
            );
        let items = section.items.clone();
        let kind = section.kind;
        let key = section.title.clone();
        if let fastube_core::models::ShelfKind::Rows(per) = kind {
            // compact multi-column grid (Song mixes / Covers and remixes shape)
            let per = (per.max(2)) as usize;
            let mut columns: Vec<gpui::AnyElement> = Vec::new();
            for (ci, group) in items.chunks(per).enumerate() {
                let mut col = div().flex().flex_col().w(px(372.)).flex_none();
                for (ri, meta) in group.iter().enumerate() {
                    col = col.child(self.grid_row(meta, ci * per + ri, cx));
                }
                columns.push(col.into_any_element());
            }
            return div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(header)
                .child(
                    div()
                        .flex()
                        .gap(px(16.))
                        .flex_wrap()
                        .items_start()
                        .children(columns),
                )
                .into_any_element();
        }
        // Cards carousel: single scrollable row + arrow paging
        let handle = self.carousel_handles.entry(key).or_default().clone();
        let car_id = gpui::SharedString::from(format!("car-{}", section.title));
        let left_handle = handle.clone();
        let right_handle = handle.clone();
        header = header.child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(
                    div()
                        .id(gpui::ElementId::NamedInteger("car-left".into(), 0))
                        .cursor_pointer()
                        .p(px(4.))
                        .rounded(px(6.))
                        .text_color(t.fg2())
                        .hover(move |s| s.bg(gpui::rgba(0xFFFFFF1A)))
                        .on_click(move |_, _, _| {
                            let off = left_handle.offset();
                            left_handle.set_offset(gpui::point(
                                px((f32::from(off.x) - 900.0).max(0.0)),
                                px(0.),
                            ));
                        })
                        .child(ic("chev-left", 18., t.fg2())),
                )
                .child(
                    div()
                        .id(gpui::ElementId::NamedInteger("car-right".into(), 0))
                        .cursor_pointer()
                        .p(px(4.))
                        .rounded(px(6.))
                        .text_color(t.fg2())
                        .hover(move |s| s.bg(gpui::rgba(0xFFFFFF1A)))
                        .on_click(move |_, _, _| {
                            let off = right_handle.offset();
                            right_handle
                                .set_offset(gpui::point(px(f32::from(off.x) + 900.0), px(0.)));
                        })
                        .child(ic("chev-right", 18., t.fg2())),
                ),
        );
        let mut tiles = Vec::new();
        for (i, meta) in items.iter().enumerate() {
            tiles.push(self.feed_tile(meta, i, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(header)
            .child(
                div()
                    .id(car_id)
                    .overflow_x_scroll()
                    .track_scroll(&handle)
                    .child(div().flex().gap(px(18.)).pr(px(24.)).children(tiles)),
            )
            .into_any_element()
    }

    /// One compact grid row (40px thumb + title/line2, ytm-rs track_row shape).
    fn grid_row(
        &self,
        meta: &fastube_core::TrackMeta,
        i: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = self.theme();
        let id = meta.id.clone();
        let pid = meta.playlist_id.clone();
        let full_meta = meta.clone();
        let art = meta
            .cover_url
            .as_deref()
            .and_then(|u| self.art.get_by_key(u));
        let on = cx.listener(move |this, _, _, cx| {
            if let Some(pid) = &pid {
                this.open_playlist(pid.clone());
            } else if id.is_empty() {
                this.toast("Not playable");
            } else {
                this.play_from_meta(&full_meta);
            }
            cx.notify();
        });
        div()
            .id(gpui::ElementId::NamedInteger("grow".into(), i as u64))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(10.))
            .py(px(6.))
            .pr(px(8.))
            .rounded(px(6.))
            .hover(move |s| s.bg(gpui::rgba(0xFFFFFF12)))
            .on_click(on)
            .child(match art {
                Some(img) => gpui::img(crate::art::source(img))
                    .size(px(40.))
                    .flex_none()
                    .rounded(px(5.))
                    .overflow_hidden()
                    .into_any_element(),
                None => div()
                    .size(px(40.))
                    .flex_none()
                    .rounded(px(5.))
                    .bg(rgb(0x0F3B52))
                    .into_any_element(),
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.fg())
                            .truncate()
                            .child(meta.title.clone()),
                    )
                    .when(!meta.artist.is_empty(), |col| {
                        col.child(
                            div()
                                .text_size(px(13.))
                                .text_color(t.fg2())
                                .truncate()
                                .child(meta.artist.clone()),
                        )
                    }),
            )
            .when_some(meta.duration_secs.filter(|d| *d > 0.0), |row, secs| {
                row.child(
                    div()
                        .text_size(px(13.))
                        .text_color(t.fg3())
                        .child(crate::views::fmt_secs(secs)),
                )
            })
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
        let full_meta = fastube_core::TrackMeta {
            id: id.clone(),
            title: title.clone(),
            artist: artist.clone(),
            ..Default::default()
        };
        let on = cx.listener(move |this, _, _, cx| {
            if let Some(pid) = &pid {
                this.open_playlist(pid.clone());
            } else if id.is_empty() {
                this.toast("Not playable");
            } else {
                this.play_from_meta(&full_meta);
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
            .child(
                div()
                    .size(px(164.))
                    .flex_none()
                    .rounded(px(8.))
                    .overflow_hidden()
                    .child(match art {
                        Some(img) => gpui::img(crate::art::source(img))
                            .size_full()
                            .into_any_element(),
                        None => div().size_full().bg(rgb(0x0F3B52)).into_any_element(),
                    }),
            )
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
            .items_start()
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
                    .child(
                        div()
                            .size(px(164.))
                            .flex_none()
                            .rounded(px(8.))
                            .overflow_hidden()
                            .child(match art {
                                Some(img) => gpui::img(crate::art::source(img))
                                    .size_full()
                                    .into_any_element(),
                                None => div().size_full().bg(rgb(0x0F3B52)).into_any_element(),
                            }),
                    )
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
        let moods = div().flex().flex_wrap().gap(px(6.)).children(
            MOODS
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    let mood = m.to_string();
                    let on = cx.listener(move |this, _, _, cx| {
                        this.search_youtube(mood.clone());
                        cx.notify();
                    });
                    self.mood_chip(i, m.to_string(), Box::new(on))
                })
                .collect::<Vec<_>>(),
        );
        let mood_links: Vec<gpui::AnyElement> = self
            .explore_moods
            .iter()
            .enumerate()
            .map(|(i, link)| {
                let label = link.label.clone();
                let params = link.params.clone();
                let on = cx.listener(move |this, _, _, cx| {
                    this.fetch_mood_category(params.clone());
                    cx.notify();
                });
                self.mood_chip(i, label, Box::new(on)).into_any_element()
            })
            .collect();
        let mood_row = if mood_links.is_empty() {
            moods.into_any_element()
        } else {
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .children(mood_links)
                .into_any_element()
        };
        let sections = self.explore_feed.clone().unwrap_or_default();
        let body = if !sections.is_empty() {
            self.feed_sections_from(&sections, cx).into_any_element()
        } else {
            div()
                .text_size(px(13.))
                .text_color(self.theme().fg3())
                .child("Loading the explore feed...")
                .into_any_element()
        };
        div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(self.section_title("Moods"))
            .child(mood_row)
            .child(body)
    }

    pub fn library(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();
        let signed_in = self.signed_in;
        let tabs = ["Playlists", "Downloads", "Liked songs"];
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
                            let on_tab = (tab == "Playlists" && self.library_tab == 0)
                                || (tab == "Downloads" && self.library_tab == 1);
                            let on = cx.listener(move |this, _, _, _cx| match tab {
                                "Playlists" => {
                                    this.library_tab = 0;
                                    if this.signed_in && this.library_feed.is_none() {
                                        this.fetch_library();
                                    }
                                }
                                "Downloads" => {
                                    this.library_tab = 1;
                                }
                                _ => {
                                    if this.signed_in {
                                        this.open_playlist("FEmusic_liked_videos".to_string());
                                    } else {
                                        this.toast("Sign in to see your liked songs");
                                    }
                                }
                            });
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
            .child(if self.library_tab == 1 {
                // Downloads tab: the deduped store index.
                let entries = self.downloads.clone();
                let t = self.theme();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .when(entries.is_empty(), |s| {
                        s.child(
                            div()
                                .text_size(px(13.))
                                .text_color(t.fg3())
                                .child("No downloads yet. Use the dl button on playlist rows."),
                        )
                    })
                    .children(
                        entries
                            .iter()
                            .map(|e| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.))
                                    .px(px(10.))
                                    .py(px(8.))
                                    .rounded(px(8.))
                                    .hover(move |s| s.bg(t.hover()))
                                    .child(
                                        div()
                                            .w(px(30.))
                                            .text_size(px(11.))
                                            .text_color(t.fg3())
                                            .child("dl"),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_size(px(13.))
                                                    .text_color(t.fg())
                                                    .truncate()
                                                    .child(e.title.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(t.fg3())
                                                    .truncate()
                                                    .child(e.artist.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(t.fg3())
                                            .child(format!("{}.m4a", e.video_id)),
                                    )
                            })
                            .collect::<Vec<_>>(),
                    )
                    .into_any_element()
            } else {
                div().into_any_element()
            })
            .when(self.library_tab == 0, |page| {
                page.child({
                    let sections = self.library_feed.clone().unwrap_or_default();
                    if !sections.is_empty() {
                        self.feed_sections_from(&sections, cx).into_any_element()
                    } else {
                        let hint = if signed_in {
                            "Loading your library..."
                        } else {
                            "Sign in (Settings > Account) to see your playlists, liked songs and more."
                        };
                        div()
                            .text_size(px(13.))
                            .text_color(t.fg3())
                            .child(hint)
                            .into_any_element()
                    }
                })
            })
    }

    /// Post-transfer review: pick a candidate (or skip) per doubtful track, then
    /// apply the picks to the freshly created playlist.
    pub fn review_page(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme();
        let items = self.review_items.clone();
        let pending = self.review_playlist_id.is_some();

        div()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .font_family("Figtree")
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(24.))
                    .text_color(t.fg())
                    .child(format!("Review doubtful matches ({})", items.len())),
            )
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(t.fg3())
                    .child("Click a candidate to pick it, or Skip. Applying adds the picks to the imported playlist."),
            )
            .children(items.iter().enumerate().map(|(i, item)| {
                let t = self.theme();
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(12.))
                    .rounded(px(10.))
                    .bg(t.raised())
                    .border_1()
                    .border_color(t.line())
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.fg())
                            .child(format!("{} - {}", item.track_title, item.track_artist)),
                    )
                    .child(div().flex().flex_col().gap(px(2.)).children(
                        item.candidates.iter().enumerate().map(|(ci, cand)| {
                            let t = self.theme();
                            let picked = item.picked == Some(ci);
                            div()
                                .id(gpui::ElementId::NamedInteger(
                                    "rcand".into(),
                                    (i * 100 + ci) as u64,
                                ))
                                .cursor_pointer()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .px(px(8.))
                                .py(px(5.))
                                .rounded(px(6.))
                                .text_size(px(12.5))
                                .when(picked, |s| {
                                    s.bg(t.accent_a()).text_color(rgb(0x101014))
                                })
                                .when(!picked, |s| {
                                    s.text_color(t.fg2()).hover(move |s| s.bg(t.hover()))
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(item) = this.review_items.get_mut(i) {
                                        item.picked = if item.picked == Some(ci) { None } else { Some(ci) };
                                    }
                                    cx.notify();
                                }))
                                .child(if picked { "* " } else { "" }.to_string()
                                    + &format!("{} - {}", cand.title, cand.artist))
                        })
                        .collect::<Vec<_>>(),
                    ))
                    .child(
                        div()
                            .id(gpui::ElementId::NamedInteger("rskip".into(), i as u64))
                            .cursor_pointer()
                            .text_size(px(11.5))
                            .text_color(t.fg3())
                            .hover(move |s| s.text_color(t.fg()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(item) = this.review_items.get_mut(i) {
                                    item.picked = None;
                                    item.candidates.clear(); // mark skipped visually
                                }
                                cx.notify();
                            }))
                            .child("Skip this track"),
                    )
            }))
            .when(pending && !items.is_empty(), |s| {
                s.child(
                    div()
                        .id("review-apply")
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .h(px(40.))
                        .rounded(px(20.))
                        .bg(t.accent_a())
                        .text_color(rgb(0x101014))
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(13.))
                        .hover(|s| s.opacity(0.92))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let picks: Vec<String> = this
                                .review_items
                                .iter()
                                .filter_map(|item| {
                                    item.picked
                                        .and_then(|ci| item.candidates.get(ci))
                                        .map(|c| c.id.clone())
                                })
                                .collect();
                            let Some(pid) = this.review_playlist_id.clone() else {
                                return;
                            };
                            if picks.is_empty() {
                                this.toast("No picks to apply");
                                cx.notify();
                                return;
                            }
                            let events = this.transfer_tx.clone();
                            let count = picks.len();
                            std::thread::Builder::new()
                                .name("fastube-review-apply".into())
                                .spawn(move || {
                                    let result =
                                        fastube_core::innertube::add_playlist_items(&pid, &picks);
                                    match result {
                                        Ok(()) => {
                                            let _ = events.send(
                                                fastube_core::spotify::TransferEvent::ReviewApplied(count),
                                            );
                                        }
                                        Err(e) => {
                                            let _ = events.send(
                                                fastube_core::spotify::TransferEvent::Failed(e),
                                            );
                                        }
                                    }
                                })
                                .ok();
                            this.toast(format!("Applying {count} picks..."));
                            cx.notify();
                        }))
                        .child("Apply picks"),
                )
            })
    }

    /// Real playlist/album page: browsed header + clickable rows with the
    /// find-in-list filter (id = MPREbpf... / VL...).
    pub fn playlist(
        &mut self,
        id: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme();
        let filter = self.filter.read(cx).value().to_lowercase();
        let sort_label = self.playlist_sort.label();

        // Owned snapshot (Arc'd art) so the uniform_list closure stays 'static.
        let (pl_title, pl_subtitle, pl_cover, pl_owner, pl_count, pl_total, pl_desc) =
            match self.playlist_page.as_ref() {
                Some(p) if p.id == id => (
                    p.title.clone(),
                    p.subtitle.clone(),
                    p.cover.clone().and_then(|u| self.art.get_by_key(&u)),
                    p.owner.clone(),
                    p.track_count,
                    p.total_duration_secs,
                    p.description.clone(),
                ),
                _ => (
                    String::new(),
                    String::new(),
                    None,
                    String::new(),
                    None,
                    0.0,
                    None,
                ),
            };
        let track_total = match self.playlist_page.as_ref() {
            Some(p) if p.id == id => p.tracks.len(),
            _ => 0,
        };
        let shown_count = pl_count.unwrap_or(track_total);
        let byline = if !pl_owner.is_empty() && shown_count > 0 {
            format!("{} \u{2022} {} songs", pl_owner, shown_count)
        } else if !pl_owner.is_empty() {
            pl_owner.clone()
        } else if shown_count > 0 {
            format!("{} songs", shown_count)
        } else {
            pl_subtitle.clone()
        };
        let meta_line = if pl_total > 60.0 {
            format!(
                "{} songs \u{2022} {} min",
                shown_count,
                (pl_total / 60.0).round() as i64
            )
        } else {
            String::new()
        };
        let mut rows: Vec<PlRow> = match self.playlist_page.as_ref() {
            Some(p) if p.id == id => p
                .tracks
                .iter()
                .filter(|tr| {
                    filter.is_empty()
                        || tr.title.to_lowercase().contains(&filter)
                        || tr.artist.to_lowercase().contains(&filter)
                })
                .map(|tr| PlRow {
                    id: tr.id.clone(),
                    title: tr.title.clone(),
                    artist: tr.artist.clone(),
                    album: tr.album.clone(),
                    dur: tr.duration_secs.map(clock_label).unwrap_or_default(),
                    dur_secs: tr.duration_secs.unwrap_or(0.0),
                    cover: tr.cover_url.clone(),
                    img: tr.cover_url.as_deref().and_then(|u| self.art.get_by_key(u)),
                })
                .collect(),
            _ => Vec::new(),
        };
        match self.playlist_sort {
            SortMode::Title => {
                rows.sort_by_key(|a| a.title.to_lowercase());
            }
            SortMode::Artist => {
                rows.sort_by_key(|a| a.artist.to_lowercase());
            }
            SortMode::Duration => rows.sort_by(|a, b| b.dur_secs.total_cmp(&a.dur_secs)),
            SortMode::PlaylistOrder => {}
        }
        let loading = self.playlist_loading;
        // Rows as a queue snapshot: Play / Shuffle / row clicks all queue the list.
        let queue_metas: Vec<fastube_core::TrackMeta> = rows
            .iter()
            .map(|r| fastube_core::TrackMeta {
                id: r.id.clone(),
                title: r.title.clone(),
                artist: r.artist.clone(),
                duration_secs: (r.dur_secs > 0.0).then_some(r.dur_secs),
                cover_url: r.cover.clone(),
                ..Default::default()
            })
            .collect();
        let queue_metas = std::sync::Arc::new(queue_metas);
        let queue_source = if pl_title.is_empty() {
            "Playlist".to_string()
        } else {
            pl_title.clone()
        };
        let id_strip = id.strip_prefix("VL").unwrap_or(&id).to_string();
        let metas_play = queue_metas.clone();
        let source_play = queue_source.clone();
        let metas_shuffle = queue_metas.clone();
        let source_shuffle = queue_source.clone();
        let metas_download = queue_metas.clone();
        let metas_more = queue_metas.clone();
        let id_strip_more = id_strip.clone();

        // List-driven page: fill the scroll viewport (uniform_list needs a definite
        // height; a content-sized root collapses the virtual list to zero rows).
        div()
            .h_full()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(12.))
            // header: cover + title + counts
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_end()
                    .gap(px(22.))
                    .child(match pl_cover {
                        Some(img) => gpui::img(crate::art::source(img))
                            .size(px(232.))
                            .rounded(px(10.))
                            .overflow_hidden()
                            .into_any_element(),
                        None => art_swatch(0x2b1a4d, 232., 10.).into_any_element(),
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.fg2())
                                    .child("PLAYLIST"),
                            )
                            .child(
                                div()
                                    .font_family("Figtree")
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(px(40.))
                                    .when(pl_title.is_empty(), |s| s.text_color(t.fg3()))
                                    .text_color(t.fg())
                                    .child(if pl_title.is_empty() {
                                        if loading {
                                            "Loading...".to_string()
                                        } else {
                                            "Open a playlist from Home".to_string()
                                        }
                                    } else {
                                        pl_title
                                    }),
                            )
                            .when(!byline.is_empty(), |col| {
                                col.child(div().text_size(px(15.)).text_color(t.fg()).child(byline))
                            })
                            .when(!meta_line.is_empty(), |col| {
                                col.child(
                                    div()
                                        .text_size(px(13.5))
                                        .text_color(t.fg2())
                                        .child(meta_line),
                                )
                            })
                            .when_some(pl_desc.filter(|d| !d.is_empty()), |col, mut desc| {
                                if desc.chars().count() > 180 {
                                    desc = format!(
                                        "{}...",
                                        desc.chars().take(180).collect::<String>()
                                    );
                                }
                                col.child(
                                    div()
                                        .text_size(px(13.5))
                                        .text_color(t.fg2())
                                        .max_w(px(560.))
                                        .child(desc),
                                )
                            }),
                    ),
            )
            // actions: play / shuffle / sort / find-in-list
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
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.play_queue_from_metas(
                                    metas_play.as_ref().clone(),
                                    0,
                                    source_play.clone(),
                                );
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
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let metas = metas_shuffle.as_ref().clone();
                                let n = metas.len();
                                if n == 0 {
                                    this.toast("Nothing to shuffle");
                                } else {
                                    let idx = std::time::SystemTime::now()
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .map(|d| d.subsec_nanos() as usize)
                                        .unwrap_or(0)
                                        % n;
                                    this.play_queue_from_metas(metas, idx, source_shuffle.clone());
                                }
                                cx.notify();
                            }))
                            .child("Shuffle"),
                    )
                    .child(
                        div()
                            .id("pl-download")
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(7.))
                            .h(px(38.))
                            .px(px(16.))
                            .rounded(px(19.))
                            .bg(rgba(0xFFFFFF14))
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.fg())
                            .hover(move |s| s.bg(rgba(0xFFFFFF22)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let tracks = crate::appview::queue_from_metas(&metas_download);
                                let n = tracks.len();
                                if n > 0 {
                                    this.run_menu_action(
                                        crate::appview::MenuAction::Download(tracks),
                                        cx,
                                    );
                                }
                                cx.notify();
                            }))
                            .child(ic("download", 17., t.fg()))
                            .child("Download"),
                    )
                    .child(
                        div()
                            .id("pl-more")
                            .cursor_pointer()
                            .size(px(38.))
                            .rounded(px(19.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgba(0xFFFFFF14))
                            .hover(move |s| s.bg(rgba(0xFFFFFF22)))
                            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                                let pos = event.position();
                                let tracks = crate::appview::queue_from_metas(&metas_more);
                                let link = format!(
                                    "https://music.youtube.com/playlist?list={id_strip_more}"
                                );
                                this.open_menu(
                                    f32::from(pos.x),
                                    f32::from(pos.y),
                                    vec![
                                        crate::appview::MenuItem {
                                            label: "Add all to queue".into(),
                                            icon: "list-plus",
                                            action: crate::appview::MenuAction::AppendAll(
                                                tracks.clone(),
                                            ),
                                        },
                                        crate::appview::MenuItem {
                                            label: "Download all".into(),
                                            icon: "download",
                                            action: crate::appview::MenuAction::Download(tracks),
                                        },
                                        crate::appview::MenuItem {
                                            label: "Copy playlist link".into(),
                                            icon: "queue",
                                            action: crate::appview::MenuAction::CopyText(link),
                                        },
                                    ],
                                );
                                cx.notify();
                            }))
                            .child(ic("more", 17., t.fg())),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("pl-sort")
                            .cursor_pointer()
                            .h(px(38.))
                            .px(px(16.))
                            .flex()
                            .items_center()
                            .rounded(px(19.))
                            .bg(rgba(0xFFFFFF14))
                            .text_size(px(14.))
                            .text_color(t.fg())
                            .hover(move |s| s.bg(rgba(0xFFFFFF22)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.playlist_sort = this.playlist_sort.next();
                                cx.notify();
                            }))
                            .child(format!("Sort: {sort_label}")),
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
                                    .appearance(false)
                                    .h_full()
                                    .flex_1(),
                            ),
                    ),
            )
            // rows
            .child(if rows.is_empty() {
                div()
                    .flex_1()
                    .pt(px(20.))
                    .text_size(px(13.))
                    .text_color(t.fg3())
                    .child(if loading {
                        "Loading playlist...".to_string()
                    } else if track_total == 0 {
                        "No tracks (empty or unavailable).".to_string()
                    } else {
                        "No matches for the filter.".to_string()
                    })
                    .into_any_element()
            } else {
                // uniform_list renders with &mut App (no entity Context), so rows take an
                // Entity handle and update through it.
                let view = cx.entity();
                let queue_snapshot = queue_metas.clone();
                div()
                    .flex_1()
                    .min_h_0()
                    .child(
                        uniform_list("pltracks", rows.len(), move |range, _window, _app| {
                            range
                                .clone()
                                .zip(rows[range].iter())
                                .map(|(i, row)| {
                                    pl_track_row(i, row, t, &view, &queue_snapshot, &queue_source)
                                })
                                .collect::<Vec<_>>()
                        })
                        .h_full(),
                    )
                    .into_any_element()
            })
    }
}

/// One rendered playlist row: owned data + an optional decoded cover.
struct PlRow {
    id: String,
    title: String,
    artist: String,
    album: Option<String>,
    dur: String,
    dur_secs: f64,
    cover: Option<String>,
    img: Option<std::sync::Arc<gpui::RenderImage>>,
}

fn clock_label(secs: f64) -> String {
    let s = secs.round() as i64;
    let (h, rem) = (s / 3600, s % 3600);
    if h > 0 {
        format!("{}:{:02}:{:02}", h, rem / 60, rem % 60)
    } else {
        format!("{}:{:02}", rem / 60, rem % 60)
    }
}

fn pl_track_row(
    i: usize,
    row: &PlRow,
    t: crate::theme::Theme,
    view: &gpui::Entity<AppView>,
    queue: &std::sync::Arc<Vec<fastube_core::TrackMeta>>,
    source: &str,
) -> impl IntoElement + use<> {
    let view = view.clone();
    let dl_view = view.clone();
    let dl_id = row.id.clone();
    let dl_title = row.title.clone();
    let dl_artist = row.artist.clone();
    let dl_dur = row.dur_secs;
    let dl_cover = row.cover.clone();
    let click_queue = queue.clone();
    let click_source = source.to_string();
    // Row context menu data (play next / add to queue / download / copy link).
    let menu_view = view.clone();
    let menu_track = fastube_core::TrackMeta {
        id: row.id.clone(),
        title: row.title.clone(),
        artist: row.artist.clone(),
        duration_secs: (row.dur_secs > 0.0).then_some(row.dur_secs),
        cover_url: row.cover.clone(),
        ..Default::default()
    };
    let queue_track = crate::appview::QueueTrack::from_meta(&menu_track);
    div()
        .id(ElementId::NamedInteger("ptr".into(), i as u64))
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .px(px(10.))
        .py(px(6.))
        .rounded(px(6.))
        .hover(move |s| s.bg(gpui::rgba(0xFFFFFF12)))
        .on_click(move |_, _, app| {
            let queue = click_queue.clone();
            let source = click_source.clone();
            view.update(app, |this, cx| {
                this.play_queue_from_metas((*queue).clone(), i, source);
                cx.notify();
            });
        })
        .child(
            div()
                .w(px(30.))
                .text_size(px(13.))
                .text_color(t.fg3())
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
                .child(match row.img.clone() {
                    Some(img) => gpui::img(crate::art::source(img))
                        .size(px(40.))
                        .rounded(px(5.))
                        .overflow_hidden()
                        .into_any_element(),
                    None => art_swatch(0x0F3B52, 40., 5.).into_any_element(),
                })
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(14.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.fg())
                                .truncate()
                                .child(row.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(t.fg2())
                                .truncate()
                                .child(row.artist.clone()),
                        ),
                ),
        )
        .when_some(row.album.clone(), |row_el, album| {
            row_el.child(
                div()
                    .w(px(220.))
                    .flex_none()
                    .text_size(px(13.5))
                    .text_color(t.fg2())
                    .truncate()
                    .child(album),
            )
        })
        .child(
            div()
                .w(px(52.))
                .text_size(px(13.))
                .text_color(t.fg2())
                .text_right()
                .child(row.dur.clone()),
        )
        .child(
            div()
                .id(ElementId::NamedInteger("dl".into(), i as u64))
                .cursor_pointer()
                .w(px(34.))
                .flex()
                .justify_center()
                .text_color(t.fg3())
                .hover(move |s| s.text_color(t.accent_a()))
                .on_click(move |_, _, app| {
                    let dl_view = dl_view.clone();
                    let (dl_id, dl_title, dl_artist, dl_dur, dl_cover) = (
                        dl_id.clone(),
                        dl_title.clone(),
                        dl_artist.clone(),
                        dl_dur,
                        dl_cover.clone(),
                    );
                    dl_view.update(app, |this, cx| {
                        this.request_download(dl_id, dl_title, dl_artist, dl_dur, dl_cover);
                        cx.notify();
                    });
                })
                .child(ic("download", 15., t.fg3())),
        )
        .child(
            div()
                .id(ElementId::NamedInteger("pmore".into(), i as u64))
                .cursor_pointer()
                .w(px(30.))
                .flex()
                .justify_center()
                .text_color(t.fg3())
                .hover(move |s| s.text_color(t.fg()))
                .on_click(move |event: &ClickEvent, _, app| {
                    let menu_view = menu_view.clone();
                    let menu_track = menu_track.clone();
                    let queue_track = queue_track.clone();
                    let pos = event.position();
                    menu_view.update(app, |this, cx| {
                        this.open_menu(
                            f32::from(pos.x),
                            f32::from(pos.y),
                            vec![
                                crate::appview::MenuItem {
                                    label: "Play next".into(),
                                    icon: "skip-fwd",
                                    action: crate::appview::MenuAction::PlayNext(
                                        queue_track.clone(),
                                    ),
                                },
                                crate::appview::MenuItem {
                                    label: "Add to queue".into(),
                                    icon: "list-plus",
                                    action: crate::appview::MenuAction::Append(queue_track.clone()),
                                },
                                crate::appview::MenuItem {
                                    label: "Download".into(),
                                    icon: "download",
                                    action: crate::appview::MenuAction::Download(vec![
                                        crate::appview::QueueTrack::from_meta(&menu_track),
                                    ]),
                                },
                                crate::appview::MenuItem {
                                    label: "Copy link".into(),
                                    icon: "queue",
                                    action: crate::appview::MenuAction::CopyText(format!(
                                        "https://music.youtube.com/watch?v={}",
                                        menu_track.id
                                    )),
                                },
                            ],
                        );
                        cx.stop_propagation();
                        cx.notify();
                    });
                })
                .child(ic("more", 15., t.fg3())),
        )
}
