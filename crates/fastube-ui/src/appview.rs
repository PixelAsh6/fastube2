// The root view: state, actions, and the frame composition.

use crate::palette_cmd::Cmd;
use crate::state::{Clock, Route, Toast, history_push};
use crate::theme::{Accent, Theme, ThemeMode};
use gpui::prelude::*;
use gpui::{
    App, Context, Entity, KeyBinding, Render, Window, actions, div, linear_color_stop,
    linear_gradient,
};
use gpui_kit::component::input::InputState;
use std::time::Instant;

actions!(fastube, [OpenPalette, CloseOverlay]);

pub struct AppView {
    // navigation
    pub history: Vec<Route>,
    pub hist_pos: usize,
    // theme
    pub mode: ThemeMode,
    pub accent: Accent,
    pub accent_anim: Option<(Instant, u32, u32)>,
    // shell
    pub folded: bool,
    // playback (demo clock; the real engine lands in M2)
    pub clock: Clock,
    pub volume: i32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: bool,
    pub lyrics_lit: bool,
    pub queue_lit: bool,
    // overlays
    pub devices_open: bool,
    pub party_open: bool,
    pub party_sync: bool,
    pub settings_open: bool,
    pub settings_tab: usize,
    pub palette_open: bool,
    pub toasts: Vec<Toast>,
    // inputs
    pub search: Entity<InputState>,
    pub filter: Entity<InputState>,
    pub pal_input: Entity<InputState>,
}

impl AppView {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search songs, albums, artists"));
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Find in this list"));
        let pal_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search pages, settings, playlists and actions")
        });
        Self {
            history: vec![Route::Home],
            hist_pos: 0,
            mode: ThemeMode::Dark,
            accent: Accent::Teal,
            accent_anim: None,
            folded: false,
            clock: Clock::new(664., 48.5),
            volume: 35,
            muted: false,
            shuffle: false,
            repeat: false,
            lyrics_lit: false,
            queue_lit: false,
            devices_open: false,
            party_open: false,
            party_sync: false,
            settings_open: false,
            settings_tab: 0,
            palette_open: false,
            toasts: Vec::new(),
            search,
            filter,
            pal_input,
        }
    }

    pub fn route(&self) -> Route {
        self.history[self.hist_pos]
    }

    pub fn navigate(&mut self, route: Route) {
        history_push(&mut self.history, &mut self.hist_pos, route);
    }

    pub fn theme(&self) -> Theme {
        let (a, b) = self.accent_rgb();
        Theme {
            mode: self.mode,
            accent_a_rgb: a,
            accent_b_rgb: b,
        }
    }

    /// Current accent colors, interpolated during a crossfade.
    pub fn accent_rgb(&self) -> (u32, u32) {
        let (a, b) = self.accent.pair_rgb();
        match self.accent_anim {
            Some((start, fa, fb)) => {
                let t = (start.elapsed().as_secs_f64() / 0.45).clamp(0., 1.) as f32;
                (mix_u32(fa, a, t), mix_u32(fb, b, t))
            }
            None => (a, b),
        }
    }

    pub fn set_accent(&mut self, accent: Accent) {
        let (fa, fb) = self.accent_rgb();
        self.accent_anim = Some((Instant::now(), fa, fb));
        self.accent = accent;
    }

    pub fn cycle_accent(&mut self) {
        self.set_accent(self.accent.next());
        self.toast(format!("Accent: {}", self.accent.name()));
    }

    pub fn set_mode(&mut self, mode: ThemeMode) {
        self.mode = mode;
        self.toast(match mode {
            ThemeMode::Dark => "Dark theme",
            ThemeMode::Light => "Light theme",
        });
    }

    pub fn accent_settled(&self) -> bool {
        match self.accent_anim {
            Some((start, _, _)) => start.elapsed().as_secs_f64() >= 0.45,
            None => true,
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toasts.push(Toast {
            text: text.into(),
            at: Instant::now(),
        });
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
    }

    pub fn toast_alive(&self) -> bool {
        self.toasts
            .iter()
            .any(|t| t.at.elapsed().as_secs_f64() < 2.4)
    }

    pub fn run_cmd(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Nav(route) => {
                self.palette_open = false;
                self.navigate(route);
            }
            Cmd::ThemeToggle => {
                self.palette_open = false;
                self.settings_open = true;
                self.settings_tab = 3;
            }
            Cmd::AccentCycle => self.cycle_accent(),
            Cmd::Devices => {
                self.palette_open = false;
                self.devices_open = !self.devices_open;
            }
        }
    }
}

fn mix_u32(from: u32, to: u32, t: f32) -> u32 {
    let a = [
        ((from >> 16) & 0xFF) as f32,
        ((from >> 8) & 0xFF) as f32,
        (from & 0xFF) as f32,
    ];
    let b = [
        ((to >> 16) & 0xFF) as f32,
        ((to >> 8) & 0xFF) as f32,
        (to & 0xFF) as f32,
    ];
    let ch = |i: usize| (a[i] + (b[i] - a[i]) * t.clamp(0., 1.)).round() as u32;
    (ch(0) << 16) | (ch(1) << 8) | ch(2)
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme();

        let root = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(t.bg())
            .text_color(t.fg())
            .on_action(cx.listener(|this, _: &OpenPalette, _, cx| {
                this.palette_open = true;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| {
                if this.palette_open {
                    this.palette_open = false;
                } else if this.settings_open {
                    this.settings_open = false;
                } else if this.devices_open {
                    this.devices_open = false;
                }
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(self.sidebar(cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .bg(linear_gradient(
                                180.,
                                linear_color_stop(t.accent_a(), 0.),
                                linear_color_stop(t.home_end(), 1.),
                            ))
                            .child(self.top_bar(window, cx))
                            .child(
                                div()
                                    .id("pagescroll")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .child(self.page(window, cx)),
                            ),
                    ),
            )
            .child(self.player_bar(window, cx))
            .when(self.devices_open, |s| {
                s.child(self.devices_popup(window, cx))
            })
            .when(self.settings_open, |s| {
                s.child(self.settings_modal(window, cx))
            })
            .when(self.palette_open, |s| {
                s.child(self.palette_overlay(window, cx))
            })
            .child(self.toasts());

        if self.clock.playing() || !self.accent_settled() || self.toast_alive() {
            window.request_animation_frame();
        }

        root
    }
}

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("ctrl-k", OpenPalette, None),
        KeyBinding::new("escape", CloseOverlay, None),
    ]
}

pub const WINDOW_MIN: (f32, f32) = (720., 520.);
pub const WINDOW_START: (f32, f32) = (1180., 780.);
