// Right panel host (M5): lyrics (LRCLIB, synced highlight + click-to-seek) and the queue
// (local playlist order; streamed current on top). One panel at a time - the player bar
// toggles already enforce that.

use crate::appview::AppView;
use gpui::prelude::*;
use gpui::{
    Context, ElementId, FontWeight, IntoElement, Styled, Window, div, px, rgb, rgba, uniform_list,
};

const PANEL_W: f32 = 360.;

impl AppView {
    /// Lyric lines scrolled to the active one; click a line to seek there.
    pub fn lyrics_panel(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme();
        let (pos, _dur) = self.audio_pos_dur();
        let lyrics = self.lyrics.clone();

        // Active line index + owned row snapshot for the 'static uniform_list closure.
        let active = lyrics.as_ref().and_then(|l| {
            l.lines
                .iter()
                .position(|line| line.start <= pos && line.end.is_none_or(|end| pos < end))
        });
        let rows: Vec<(String, f64)> = lyrics
            .as_ref()
            .map(|l| {
                l.lines
                    .iter()
                    .map(|line| (line.text.clone(), line.start))
                    .collect()
            })
            .unwrap_or_default();
        let synced = lyrics.as_ref().map(|l| l.synced).unwrap_or(false);
        let instrumental = lyrics.as_ref().map(|l| l.instrumental).unwrap_or(false);
        let view = cx.entity();
        let handle = self.lyrics_scroll.clone();
        if let Some(i) = active {
            handle.scroll_to_item(i, gpui::ScrollStrategy::Top);
        }

        div()
            .absolute()
            .top_0()
            .right_0()
            .bottom(px(88.))
            .w(px(PANEL_W))
            .bg(rgba(0x16131AD9))
            .border_l_1()
            .border_color(t.line())
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(48.))
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .font_family("Figtree")
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(15.))
                            .text_color(t.fg())
                            .child("Lyrics"),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("lyr-close")
                            .cursor_pointer()
                            .px(px(10.))
                            .text_color(t.fg3())
                            .hover(move |s| s.text_color(t.fg()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.lyrics_lit = false;
                                cx.notify();
                            }))
                            .child("x"),
                    ),
            )
            .child(if rows.is_empty() {
                div()
                    .flex_1()
                    .p(px(16.))
                    .text_size(px(13.))
                    .text_color(t.fg3())
                    .child(if instrumental {
                        "Instrumental.".to_string()
                    } else if self.lyrics_loading {
                        "Looking up lyrics...".to_string()
                    } else {
                        "No lyrics found for this track.".to_string()
                    })
                    .into_any_element()
            } else if synced {
                div()
                    .flex_1()
                    .min_h_0()
                    .px(px(12.))
                    .child(
                        uniform_list("lyrics", rows.len(), move |range, _window, _app| {
                            range
                                .clone()
                                .zip(rows[range].iter())
                                .map(|(i, (text, start))| {
                                    lyric_row(
                                        i,
                                        text,
                                        *start,
                                        i == active.unwrap_or(usize::MAX),
                                        view.clone(),
                                    )
                                })
                                .collect::<Vec<_>>()
                        })
                        .track_scroll(&handle)
                        .h_full(),
                    )
                    .into_any_element()
            } else {
                // Unsynced: static block, no seek affordances.
                div()
                    .id("lyr-plain")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(16.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .children(
                        rows.into_iter()
                            .map(|(text, _)| {
                                div().text_size(px(13.)).text_color(t.fg2()).child(text)
                            })
                            .collect::<Vec<_>>(),
                    )
                    .into_any_element()
            })
    }

    /// Queue: the local playlist order (streams show as Now playing on top).
    pub fn queue_panel(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme();
        let (title, _artist) = self.now_playing_label();
        let idx = self.audio_idx;
        let rows: Vec<String> = self
            .audio_playlist
            .iter()
            .map(|p| {
                p.file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .collect();
        let len = rows.len();

        div()
            .absolute()
            .top_0()
            .right_0()
            .bottom(px(88.))
            .w(px(PANEL_W))
            .bg(rgba(0x16131AD9))
            .border_l_1()
            .border_color(t.line())
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(48.))
                    .px(px(16.))
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .font_family("Figtree")
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(15.))
                            .text_color(t.fg())
                            .child("Queue"),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("q-close")
                            .cursor_pointer()
                            .px(px(10.))
                            .text_color(t.fg3())
                            .hover(move |s| s.text_color(t.fg()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.queue_lit = false;
                                cx.notify();
                            }))
                            .child("x"),
                    ),
            )
            .child(
                div()
                    .px(px(16.))
                    .py(px(6.))
                    .text_size(px(10.5))
                    .text_color(t.fg3())
                    .child("NOW PLAYING"),
            )
            .child(
                div()
                    .px(px(16.))
                    .py(px(6.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.accent_a())
                    .truncate()
                    .child(title),
            )
            .child(if len > 1 {
                div()
                    .px(px(16.))
                    .py(px(6.))
                    .text_size(px(10.5))
                    .text_color(t.fg3())
                    .child("NEXT UP")
                    .into_any_element()
            } else {
                div().into_any_element()
            })
            .child(
                div()
                    .id("q-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children((idx + 1..len).map(|i| {
                        let view = cx.entity();
                        let label = rows[i].clone();
                        queue_row(i, label, len, view)
                    })),
            )
    }
}

fn lyric_row(
    i: usize,
    text: &str,
    start: f64,
    active: bool,
    view: gpui::Entity<AppView>,
) -> impl IntoElement + use<> {
    let text = text.to_string();
    let view = view.clone();
    div()
        .id(ElementId::NamedInteger("lyr".into(), i as u64))
        .cursor_pointer()
        .px(px(10.))
        .py(px(7.))
        .rounded(px(8.))
        .hover(|s| s.bg(rgba(0xFFFFFF12)))
        .when(active, |s| {
            s.text_color(rgb(0xFFFFFF))
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!active, |s| {
            s.text_color(rgba(0xB9B2BF99)).text_size(px(13.))
        })
        .on_click(move |_, _, app| {
            let view = view.clone();
            let start = start;
            view.update(app, |this, cx| {
                let (_, dur) = this.audio_pos_dur();
                if dur > 0.0 {
                    this.audio_seek_frac(start / dur);
                }
                cx.notify();
            });
        })
        .child(text)
}

/// One upcoming row: click = jump to it; v/^ = reorder (drag reorder lands with the
/// queue polish pass - buttons are the testable floor).
fn queue_row(
    i: usize,
    label: String,
    len: usize,
    view: gpui::Entity<AppView>,
) -> impl IntoElement + use<> {
    let view_jump = view.clone();
    let view_up = view.clone();
    let view_down = view;
    div()
        .id(ElementId::NamedInteger("q".into(), i as u64))
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(16.))
        .py(px(6.))
        .child(
            div()
                .id(ElementId::NamedInteger("qj".into(), i as u64))
                .flex_1()
                .min_w_0()
                .cursor_pointer()
                .text_size(px(12.5))
                .text_color(rgba(0xB9B2BFFF))
                .truncate()
                .on_click(move |_, _, app| {
                    let view = view_jump.clone();
                    let target = i;
                    view.update(app, |this, cx| {
                        this.play_local_slot(target);
                        cx.notify();
                    });
                })
                .child(label.clone()),
        )
        .when(i > 1, |row| {
            let view = view_up.clone();
            row.child(
                div()
                    .id(ElementId::NamedInteger("qu".into(), i as u64))
                    .cursor_pointer()
                    .px(px(6.))
                    .text_color(rgba(0x8A8390FF))
                    .hover(|s| s.text_color(rgb(0xFFFFFF)))
                    .on_click(move |_, _, app| {
                        let view = view.clone();
                        let (from, to) = (i, i - 1);
                        view.update(app, |this, cx| {
                            this.queue_move(from, to);
                            cx.notify();
                        });
                    })
                    .child("^"),
            )
        })
        .when(i + 1 < len, |row| {
            let view = view_down.clone();
            row.child(
                div()
                    .id(ElementId::NamedInteger("qd".into(), i as u64))
                    .cursor_pointer()
                    .px(px(6.))
                    .text_color(rgba(0x8A8390FF))
                    .hover(|s| s.text_color(rgb(0xFFFFFF)))
                    .on_click(move |_, _, app| {
                        let view = view.clone();
                        let (from, to) = (i, i + 1);
                        view.update(app, |this, cx| {
                            this.queue_move(from, to);
                            cx.notify();
                        });
                    })
                    .child("v"),
            )
        })
}
