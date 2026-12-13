// fastube-signin: WebView2 child process for the YouTube sign-in flow (M4).
//
// Loads music.youtube.com, lets the user sign in inside the webview, then watches
// the cookie jar. Once the session cookie (SAPISID) is present, prints ONE JSON
// line {"cookie": "name=value; ..."} to stdout and exits. That stdout line is the
// handoff transport (same machine, spawned by the main app) - the only place the
// cookie value is allowed to leave this process. Empty output = user cancelled.
// The main app stores the value in Windows Credential Manager (fastube-core::secrets).

use std::io::Write;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::WindowBuilder;
use wry::WebViewBuilder;

const POLL_EVERY: std::time::Duration = std::time::Duration::from_millis(1500);

/// --spotify loads Spotify and watches for the sp_dc session cookie instead of SAPISID.
fn main() {
    let spotify = std::env::args().any(|a| a == "--spotify");
    let start_url = if spotify {
        "https://open.spotify.com/"
    } else {
        "https://music.youtube.com/"
    };
    let cookie_name = if spotify { "sp_dc" } else { "SAPISID" };
    let event_loop = EventLoop::new(); // panics when the display backend is unavailable
    let window = match WindowBuilder::new()
        .with_title("FasTUBE - Sign in to YouTube")
        .with_inner_size(tao::dpi::LogicalSize::new(430.0, 680.0))
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => {
            eprintln!("window unavailable: {e}");
            std::process::exit(2);
        }
    };

    let webview = match WebViewBuilder::new().with_url(start_url).build(&window) {
        Ok(wv) => wv,
        Err(e) => {
            eprintln!("WebView2 unavailable (install the WebView2 runtime): {e}");
            std::process::exit(3);
        }
    };

    let mut emitted = false;
    // First poll waits for the initial page load to settle.
    let mut next_poll = std::time::Instant::now() + std::time::Duration::from_secs(3);

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Poll;
        match event {
            Event::NewEvents(StartCause::Init) => {}
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                // Cancelled: nothing on stdout.
                *control_flow = ControlFlow::Exit;
            }
            Event::MainEventsCleared => {
                window.request_redraw();
            }
            Event::RedrawRequested(_) => {
                if emitted {
                    return;
                }
                if std::time::Instant::now() < next_poll {
                    return;
                }
                next_poll = std::time::Instant::now() + POLL_EVERY;
                let cookies = match webview.cookies_for_url(start_url) {
                    Ok(c) => c,
                    Err(e) => {
                        eprintln!("cookie read failed: {e}");
                        return;
                    }
                };
                let has_session = cookies
                    .iter()
                    .any(|c| c.name().eq_ignore_ascii_case(cookie_name));
                if !has_session {
                    return;
                }
                let header = cookies
                    .iter()
                    .map(|c| {
                        let value = c.value();
                        format!("{}={value}", c.name())
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                let payload = serde_json::json!({ "cookie": header });
                println!("{payload}");
                let _ = std::io::stdout().flush();
                emitted = true;
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}
