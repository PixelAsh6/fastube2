// Windows System Media Transport Controls (SMTC) for an unpackaged Win32 app.
//
// Verified against the vendored windows 0.62 source (2026-12-13): the interop trait lives in
// `Win32::System::WinRT`, factories come from `windows::core::factory::<ClassName, Interface>()`,
// and `GetForWindow<T>(&HWND) -> Result<T>` types by the return binding. The WinRT object must
// be created on a thread with an initialized apartment (MTA here), so the whole controller
// lives on its own thread and talks to the UI over two mpsc channels.

use std::sync::mpsc::{Receiver, Sender};
use std::thread::JoinHandle;

use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
    SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::{
    ISystemMediaTransportControlsInterop, RO_INIT_MULTITHREADED, RoInitialize,
};
use windows::core::HSTRING;

pub enum SmtcCmd {
    Metadata {
        title: String,
        artist: String,
    },
    Timeline {
        position_secs: f64,
        duration_secs: f64,
    },
    Playing(bool),
    Exit,
}

#[derive(Clone, Copy, Debug)]
pub enum SmtcButton {
    Play,
    Pause,
    Next,
    Previous,
}

pub struct SmtcHandle {
    tx: Sender<SmtcCmd>,
    join: Option<JoinHandle<()>>,
}

impl SmtcHandle {
    pub fn metadata(&self, title: &str, artist: &str) {
        self.tx
            .send(SmtcCmd::Metadata {
                title: title.into(),
                artist: artist.into(),
            })
            .ok();
    }

    pub fn timeline(&self, position_secs: f64, duration_secs: f64) {
        self.tx
            .send(SmtcCmd::Timeline {
                position_secs,
                duration_secs,
            })
            .ok();
    }

    pub fn playing(&self, on: bool) {
        self.tx.send(SmtcCmd::Playing(on)).ok();
    }
}

impl Drop for SmtcHandle {
    fn drop(&mut self) {
        self.tx.send(SmtcCmd::Exit).ok();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Creates the SMTC integration bound to `hwnd`. Returns the command handle and the
/// transport-button receiver (play/pause/next/prev pressed from the OS shell).
pub fn start(hwnd: isize) -> Result<(SmtcHandle, Receiver<SmtcButton>), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let (btn_tx, btn_rx) = std::sync::mpsc::channel();
    let join = std::thread::Builder::new()
        .name("fastube-smtc".into())
        .spawn(move || {
            if let Err(e) = smtc_loop(hwnd, rx, btn_tx) {
                eprintln!("smtc: {e}");
            }
        })
        .map_err(|e| format!("spawn smtc thread: {e}"))?;
    Ok((
        SmtcHandle {
            tx,
            join: Some(join),
        },
        btn_rx,
    ))
}

fn secs_span(secs: f64) -> TimeSpan {
    TimeSpan {
        Duration: (secs * 10_000_000.0).max(0.0) as i64, // 100 ns units
    }
}

fn smtc_loop(hwnd: isize, rx: Receiver<SmtcCmd>, btn_tx: Sender<SmtcButton>) -> Result<(), String> {
    unsafe {
        // Already-initialized apartments just fail with RPC_E_CHANGED_MODE / S_FALSE; ignore.
        let _ = RoInitialize(RO_INIT_MULTITHREADED);

        let interop: ISystemMediaTransportControlsInterop = windows::core::factory::<
            SystemMediaTransportControls,
            ISystemMediaTransportControlsInterop,
        >()
        .map_err(|e| format!("interop factory: {e}"))?;
        let smtc: SystemMediaTransportControls = interop
            .GetForWindow(HWND(hwnd as *mut _))
            .map_err(|e| format!("GetForWindow: {e}"))?;

        let _ = smtc.SetPlaybackStatus(MediaPlaybackStatus::Closed);
        let _ = smtc.SetIsPlayEnabled(true);
        let _ = smtc.SetIsPauseEnabled(true);
        let _ = smtc.SetIsNextEnabled(true);
        let _ = smtc.SetIsPreviousEnabled(true);

        // Without a ButtonPressed handler Windows can suspend background audio.
        let handler = TypedEventHandler::new(
            move |_sender: windows::core::Ref<'_, SystemMediaTransportControls>,
                  args: windows::core::Ref<
                '_,
                SystemMediaTransportControlsButtonPressedEventArgs,
            >| {
                if let Ok(args) = args.ok()
                    && let Ok(btn) = args.Button()
                {
                    let msg = match btn {
                        SystemMediaTransportControlsButton::Play => Some(SmtcButton::Play),
                        SystemMediaTransportControlsButton::Pause => Some(SmtcButton::Pause),
                        SystemMediaTransportControlsButton::Next => Some(SmtcButton::Next),
                        SystemMediaTransportControlsButton::Previous => Some(SmtcButton::Previous),
                        _ => None,
                    };
                    if let Some(msg) = msg {
                        btn_tx.send(msg).ok();
                    }
                }
                Ok(())
            },
        );
        smtc.ButtonPressed(&handler)
            .map_err(|e| format!("ButtonPressed: {e}"))?;

        loop {
            match rx.recv() {
                Ok(SmtcCmd::Metadata { title, artist }) => {
                    let du = smtc
                        .DisplayUpdater()
                        .map_err(|e| format!("DisplayUpdater: {e}"))?;
                    du.SetType(MediaPlaybackType::Music)
                        .map_err(|e| format!("SetType: {e}"))?;
                    let mp = du
                        .MusicProperties()
                        .map_err(|e| format!("MusicProperties: {e}"))?;
                    mp.SetTitle(&HSTRING::from(title.as_str()))
                        .map_err(|e| format!("SetTitle: {e}"))?;
                    mp.SetArtist(&HSTRING::from(artist.as_str()))
                        .map_err(|e| format!("SetArtist: {e}"))?;
                    du.Update().map_err(|e| format!("metadata update: {e}"))?;
                }
                Ok(SmtcCmd::Timeline {
                    position_secs,
                    duration_secs,
                }) => {
                    let dur = secs_span(duration_secs.max(0.0));
                    let tl = SystemMediaTransportControlsTimelineProperties::new()
                        .map_err(|e| format!("timeline props: {e}"))?;
                    tl.SetStartTime(secs_span(0.0))
                        .map_err(|e| format!("start: {e}"))?;
                    tl.SetEndTime(dur).map_err(|e| format!("end: {e}"))?;
                    tl.SetMinSeekTime(secs_span(0.0))
                        .map_err(|e| format!("minseek: {e}"))?;
                    tl.SetMaxSeekTime(dur)
                        .map_err(|e| format!("maxseek: {e}"))?;
                    tl.SetPosition(secs_span(position_secs.max(0.0)))
                        .map_err(|e| format!("position: {e}"))?;
                    smtc.UpdateTimelineProperties(&tl)
                        .map_err(|e| format!("timeline: {e}"))?;
                }
                Ok(SmtcCmd::Playing(on)) => {
                    smtc.SetPlaybackStatus(if on {
                        MediaPlaybackStatus::Playing
                    } else {
                        MediaPlaybackStatus::Paused
                    })
                    .map_err(|e| format!("status: {e}"))?;
                }
                Ok(SmtcCmd::Exit) | Err(_) => return Ok(()),
            }
        }
    }
}
