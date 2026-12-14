// FasTUBE - fastube binary. M1: shell + theme engine over the wireframe fixtures.

mod appview;
mod art;
mod assets;
mod pages;
mod palette;
mod palette_cmd;
mod panels;
mod state;
mod theme;
mod tray;
mod views;

use appview::{AppView, WINDOW_MIN, WINDOW_START, key_bindings};
use assets::Assets;
use fastube_audio::AudioEngine;
use gpui::{
    App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, point, px, size,
};
use gpui_kit::{application, init, open_window};
use std::borrow::Cow;
use std::path::PathBuf;
use std::thread;

const AUDIO_EXTS: [&str; 7] = ["m4a", "mp3", "flac", "wav", "opus", "ogg", "webm"];

/// Global Shift+Down: registers the hotkey on its own thread; fires fire over the channel
/// until the process exits. The manager must outlive the thread - it stays parked inside.
fn hotkey_thread() -> std::sync::mpsc::Receiver<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    thread::Builder::new()
        .name("fastube-hotkey".into())
        .spawn(move || {
            use global_hotkey::hotkey::{Code, HotKey, Modifiers};
            use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager};
            let manager = match GlobalHotKeyManager::new() {
                Ok(m) => m,
                Err(e) => {
                    eprintln!("global hotkeys unavailable: {e}");
                    return;
                }
            };
            let hk = HotKey::new(Some(Modifiers::SHIFT), Code::ArrowDown);
            if let Err(e) = manager.register(hk) {
                eprintln!("register Shift+Down failed: {e}");
                return;
            }
            // Manager intentionally leaks with the thread: unregistering would kill the key.
            std::mem::forget(manager);
            loop {
                match GlobalHotKeyEvent::receiver().recv() {
                    Ok(ev) if ev.state == global_hotkey::HotKeyState::Pressed => {
                        if tx.send(()).is_err() {
                            return;
                        }
                    }
                    Ok(_) => {}
                    Err(_) => return,
                }
            }
        })
        .expect("spawn hotkey thread");
    rx
}

/// `--file <path>`: a file, or a folder whose audio files play in order (M2 golden path).
fn audio_playlist_from_args() -> Vec<PathBuf> {
    let mut args = std::env::args().skip(1);
    let mut out = Vec::new();
    while let Some(a) = args.next() {
        if a != "--file" {
            continue;
        }
        let Some(p) = args.next() else { break };
        let path = PathBuf::from(p);
        if path.is_dir() {
            let mut files: Vec<PathBuf> = std::fs::read_dir(&path)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| AUDIO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
                })
                .collect();
            files.sort();
            out.extend(files);
        } else {
            out.push(path);
        }
    }
    out
}

fn main() {
    fastube_core::crash::install();
    application().with_assets(Assets).run(|cx: &mut App| {
        init(cx);
        // Body font: Inter everywhere (the ytm-rs parity decision; Figtree stays display).
        let _ = cx.text_system().add_fonts(vec![
            Cow::Borrowed(assets::INTER_REGULAR),
            Cow::Borrowed(assets::INTER_MEDIUM),
            Cow::Borrowed(assets::INTER_SEMIBOLD),
            Cow::Borrowed(assets::INTER_BOLD),
        ]);
        // gpui-kit paints its Inputs from its own global theme; default is light.
        crate::theme::sync_kit(crate::theme::ThemeMode::Dark, cx);
        // Without an AppUserModelID the Windows media overlay shows "Unknown app".
        unsafe {
            let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(
                &windows::core::HSTRING::from("PixelAsh6.FasTUBE"),
            );
        }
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
        let playlist = audio_playlist_from_args();
        // Engine and resolver always run: `--file` only seeds the queue. Without this the
        // app had no devices and could not play at all on a normal launch.
        let audio = match AudioEngine::new() {
            Ok(pair) => Some(pair),
            Err(e) => {
                eprintln!("audio engine unavailable: {e}");
                None
            }
        };
        let resolver = match fastube_core::Resolver::start() {
            Ok(r) => Some(std::sync::Arc::new(r)),
            Err(e) => {
                eprintln!("resolver unavailable: {e}");
                None
            }
        };
        let (resolve_tx, resolve_rx) = std::sync::mpsc::channel();
        let (cover_tx, cover_rx) = std::sync::mpsc::channel();
        let (search_tx, search_rx) = std::sync::mpsc::channel();
        let (feed_tx, feed_rx) = std::sync::mpsc::channel();
        let (playlist_tx, playlist_rx) = std::sync::mpsc::channel();
        let (signin_tx, signin_rx) = std::sync::mpsc::channel();
        let (library_tx, library_rx) = std::sync::mpsc::channel();
        let (lyrics_tx, lyrics_rx) = std::sync::mpsc::channel();
        let (download_tx, download_rx) = match fastube_core::downloads::start_manager() {
            Ok(pair) => pair,
            Err(e) => {
                eprintln!("download manager unavailable: {e}");
                // Downloads disabled this run: the job sender is dropped immediately.
                let (_dead_tx, rx) =
                    std::sync::mpsc::channel::<fastube_core::downloads::DownloadEvent>();
                let tx = dead_download_sender();
                (tx, rx)
            }
        };
        let hotkey_rx = hotkey_thread();
        open_window(opts, cx, |window, cx| {
            cx.new(|cx| {
                let mut view = AppView::new(
                    window,
                    cx,
                    audio,
                    playlist,
                    hotkey_rx,
                    appview::ResolveChannels {
                        resolver,
                        resolve: (resolve_tx, resolve_rx),
                        covers: (cover_tx, cover_rx),
                        search: (search_tx, search_rx),
                        feed: (feed_tx, feed_rx),
                        playlist: (playlist_tx, playlist_rx),
                        signin: (signin_tx, signin_rx),
                        library: (library_tx, library_rx),
                        lyrics: (lyrics_tx, lyrics_rx),
                        downloads: (download_tx, download_rx),
                    },
                );
                view.arm_wake(cx);
                view
            })
        })
        .detach_and_log_err(cx);
    });
}

/// A job sender with no live receiver (downloads unavailable this run).
fn dead_download_sender() -> std::sync::mpsc::Sender<fastube_core::downloads::DownloadJob> {
    let (tx, rx) = std::sync::mpsc::channel::<fastube_core::downloads::DownloadJob>();
    drop(rx);
    tx
}
