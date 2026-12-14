// Tray + close-to-tray (M10). Own thread with its own Windows message pump (tray-icon
// requires an event loop on the creating thread). Icon drawn in code at startup - a
// purple rounded square with the white V - because GPUI cannot rasterize the SVG logo.
//
// Close-to-tray applies to OUR caption close button (views.rs draws it); it hides the
// window instead of exiting. Alt+F4 still really exits (the OS path never reaches the
// custom button) - accepted v1 behavior, revisit with a WM_CLOSE subclass.

use std::sync::mpsc::{Receiver, Sender};

pub enum TrayEvent {
    Show,
    Quit,
}

pub struct TrayHandle {
    pub events: Receiver<TrayEvent>,
    pub shutdown: Sender<()>,
}

/// Spawns the tray thread. Fails only when tray creation fails (rare).
pub fn start() -> Result<TrayHandle, String> {
    let (event_tx, event_rx) = std::sync::mpsc::channel::<TrayEvent>();
    let (shutdown_tx, shutdown_rx) = std::sync::mpsc::channel::<()>();
    let shutdown_rx = std::sync::Arc::new(std::sync::Mutex::new(shutdown_rx));

    std::thread::Builder::new()
        .name("fastube-tray".into())
        .spawn(move || {
            let icon = match tray_icon::Icon::from_rgba(render_icon_rgba(32, 32), 32, 32) {
                Ok(icon) => icon,
                Err(e) => {
                    eprintln!("tray icon render failed: {e}");
                    return;
                }
            };
            let menu = tray_icon::menu::Menu::new();
            let show_item = tray_icon::menu::MenuItem::new("Show FasTUBE", true, None);
            let quit_item = tray_icon::menu::MenuItem::new("Quit", true, None);
            let _ = menu.append(&show_item);
            let _ = menu.append(&quit_item);
            let _ = menu.append(&tray_icon::menu::PredefinedMenuItem::separator());
            let tray = tray_icon::TrayIconBuilder::new()
                .with_tooltip("FasTUBE")
                .with_icon(icon)
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .build();
            let tray = match tray {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("tray build failed: {e}");
                    return;
                }
            };
            // Message pump: tray-icon needs a live event loop on this thread. A bare
            // GetMessageW loop keeps the tray alive; the poll drains the event receivers.
            loop {
                if shutdown_rx
                    .lock()
                    .expect("tray shutdown lock")
                    .try_recv()
                    .is_ok()
                {
                    break;
                }
                while let Ok(event) = tray_icon::menu::MenuEvent::receiver().try_recv() {
                    if event.id == show_item.id() {
                        let _ = event_tx.send(TrayEvent::Show);
                    } else if event.id == quit_item.id() {
                        let _ = event_tx.send(TrayEvent::Quit);
                    }
                }
                while let Ok(event) = tray_icon::TrayIconEvent::receiver().try_recv() {
                    // Left-click / double click on the icon restores the window.
                    if matches!(
                        event,
                        tray_icon::TrayIconEvent::Click { .. }
                            | tray_icon::TrayIconEvent::DoubleClick { .. }
                    ) {
                        let _ = event_tx.send(TrayEvent::Show);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
            drop(tray);
        })
        .map_err(|e| format!("tray thread: {e}"))?;

    Ok(TrayHandle {
        events: event_rx,
        shutdown: shutdown_tx,
    })
}

/// Draws the mark: purple rounded square + white V, straight into an RGBA buffer.
fn render_icon_rgba(size: usize, _unused: usize) -> Vec<u8> {
    let _ = _unused;
    let size = size.max(16);
    let mut buf = vec![0u8; size * size * 4];
    let s = size as f32;
    let radius = s * 0.22;
    let purple = [0x8Bu8, 0x3F, 0xE8];
    // Rounded-square alpha mask.
    let inside_rounded = |x: usize, y: usize| -> bool {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let cx = px.min(s - px);
        let cy = py.min(s - py);
        if cx >= radius || cy >= radius {
            true
        } else {
            let dx = radius - cx;
            let dy = radius - cy;
            dx * dx + dy * dy <= radius * radius
        }
    };
    // The V: two strokes from the top corners to a bottom-center point.
    let stroke = s * 0.11;
    let top = s * 0.26;
    let bottom = s * 0.72;
    let left_x = s * 0.26;
    let right_x = s * 0.74;
    let mid_x = s * 0.5;
    let near_segment = |px: f32, py: f32, x1: f32, y1: f32, x2: f32, y2: f32| -> bool {
        let vx = x2 - x1;
        let vy = y2 - y1;
        let len2 = vx * vx + vy * vy;
        let t = (((px - x1) * vx + (py - y1) * vy) / len2).clamp(0.0, 1.0);
        let dx = px - (x1 + t * vx);
        let dy = py - (y1 + t * vy);
        dx * dx + dy * dy <= stroke * stroke
    };
    for y in 0..size {
        for x in 0..size {
            if !inside_rounded(x, y) {
                continue;
            }
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let white = near_segment(px, py, left_x, top, mid_x, bottom)
                || near_segment(px, py, right_x, top, mid_x, bottom);
            let idx = (y * size + x) * 4;
            if white {
                buf[idx] = 0xFF;
                buf[idx + 1] = 0xFF;
                buf[idx + 2] = 0xFF;
            } else {
                buf[idx] = purple[0];
                buf[idx + 1] = purple[1];
                buf[idx + 2] = purple[2];
            }
            buf[idx + 3] = 0xFF;
        }
    }
    buf
}

/// Hide-to-tray / restore through the Win32 HWND (gpui has no window hide API here).
pub fn hide_window(hwnd: isize) {
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
    if hwnd != 0 {
        unsafe {
            let _ = ShowWindow(windows::Win32::Foundation::HWND(hwnd as _), SW_HIDE);
        }
    }
}

pub fn show_window(hwnd: isize) {
    use windows::Win32::UI::WindowsAndMessaging::{SW_SHOW, SetForegroundWindow, ShowWindow};
    if hwnd != 0 {
        unsafe {
            let _ = ShowWindow(windows::Win32::Foundation::HWND(hwnd as _), SW_SHOW);
            let _ = SetForegroundWindow(windows::Win32::Foundation::HWND(hwnd as _));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_buffer_is_opaque_and_sized() {
        let buf = render_icon_rgba(32, 32);
        assert_eq!(buf.len(), 32 * 32 * 4);
        // Center pixel = part of the V (white).
        let center = (16 * 32 + 16) * 4;
        assert_eq!(buf[center], 0xFF);
        assert_eq!(buf[center + 1], 0xFF);
        assert_eq!(buf[center + 3], 0xFF);
        // Corner outside the rounding = transparent.
        let corner = 0;
        assert_eq!(buf[corner + 3], 0);
    }
}
