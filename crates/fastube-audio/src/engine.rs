// AudioEngine facade: two decode slots (A playing, B incoming), one output stream, two
// long-lived decode threads, a command channel per slot.
//
// Roles: the active slot plays through the callback; a crossfade loads the next track into
// the inactive slot, arms a Fade (time-triggered at duration-minus-secs, or smart-switch
// triggered at the AudibleEnd event the active slot's thread emits when the trailing silence
// run passes half a second), and the callback blends both rings through mix::blend_frame.
// When the fade completes the roles swap, so A is always the hot ring.
//
// Rate model: the stream is rebuilt at the track rate on hard opens; a crossfade only starts
// when both tracks share one rate (same-rate fade or nothing - documented M2 limitation).
// WASAPI shared mode converts to the device mix rate for us.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cpal::traits::{HostTrait, StreamTrait};

use crate::clock::PositionClock;
use crate::decode::TrackSource;
use crate::device as dev;
use crate::mix::{SmartFadeState, Style, Transition, blend_frame};
use crate::ring::Feed;
use crate::smart::{SILENCE_GATE, TailBuffer};
use crate::smtc::{SmtcButton, SmtcHandle};

pub enum Event {
    /// The active source drained and the buffered audio was consumed.
    TrackEnded,
    DecodeFailed(String),
    /// The active slot detected a trailing-silence run: the smart-switch fade trigger.
    AudibleEnd,
}

enum DecodeCmd {
    Start(Box<TrackSource>),
    Seek(f64),
    Exit,
}

struct FadeArmed {
    b_slot: usize,
    /// Clock frame at which the blend begins; u64::MAX = waiting for AudibleEnd.
    start_frame: u64,
    total_frames: u64,
    style: Style,
    smart: Vec<SmartFadeState>,
}

struct EngineShared {
    feeds: [Arc<Feed>; 2],
    active: AtomicUsize,
    fade: Mutex<Option<FadeArmed>>,
    clock: PositionClock,
    volume: AtomicU32, // f32 bits, 0..1
    muted: AtomicBool,
    channels: AtomicU64,
    rate: AtomicU64,
    underruns: AtomicU64,
    /// Set once any track has been opened (first open never fades).
    has_track: AtomicBool,
    /// Output device the user picked (None = system default). Every stream rebuild
    /// (track open, rate change) must honor it or the switch silently reverts.
    device: std::sync::Mutex<Option<String>>,
}

impl EngineShared {
    fn gain(&self) -> f32 {
        if self.muted.load(Ordering::Relaxed) {
            0.0
        } else {
            f32::from_bits(self.volume.load(Ordering::Relaxed))
        }
    }
}

struct Slot {
    cmd_tx: mpsc::Sender<DecodeCmd>,
    join: Mutex<Option<JoinHandle<()>>>,
}

pub struct AudioEngine {
    shared: Arc<EngineShared>,
    slots: Mutex<[Slot; 2]>,
    stream: Mutex<Option<cpal::Stream>>,
    duration_secs: Mutex<f64>,
    pub transition: Mutex<Transition>,
    smtc: Mutex<Option<SmtcHandle>>,
}

impl AudioEngine {
    /// Creates the engine (default device, silent until a track opens) and the event
    /// receiver for the UI.
    pub fn new() -> Result<(Self, mpsc::Receiver<Event>), String> {
        let device = dev::default_device()?;
        let (rate, channels, _fmt) = dev::default_output_format(&device)?;
        let (events_tx, events_rx) = mpsc::channel();

        let capacity = (rate as usize * channels as usize).max(9_600);
        let (prod_a, feed_a) = Feed::new(capacity);
        let (prod_b, feed_b) = Feed::new(capacity);

        let shared = Arc::new(EngineShared {
            feeds: [feed_a, feed_b],
            active: AtomicUsize::new(0),
            fade: Mutex::new(None),
            clock: PositionClock::new(),
            volume: AtomicU32::new(1.0f32.to_bits()),
            muted: AtomicBool::new(false),
            channels: AtomicU64::new(channels as u64),
            rate: AtomicU64::new(rate as u64),
            underruns: AtomicU64::new(0),
            has_track: AtomicBool::new(false),
            device: std::sync::Mutex::new(None),
        });
        shared.clock.set_rate(rate);

        let slot_a = spawn_slot(0, prod_a, Arc::clone(&shared), events_tx.clone());
        let slot_b = spawn_slot(1, prod_b, Arc::clone(&shared), events_tx.clone());

        let stream = open_stream_at(&device, Arc::clone(&shared), rate, channels)?;
        let engine = Self {
            shared,
            slots: Mutex::new([slot_a, slot_b]),
            stream: Mutex::new(Some(stream)),
            duration_secs: Mutex::new(0.0),
            transition: Mutex::new(Transition::default()),
            smtc: Mutex::new(None),
        };
        Ok((engine, events_rx))
    }

    /// Binds Windows SMTC to the window. Returns the OS transport-button receiver.
    pub fn start_smtc(&self, hwnd: isize) -> Result<Receiver<SmtcButton>, String> {
        let (handle, rx) = crate::smtc::start(hwnd)?;
        *self.smtc.lock().expect("smtc mutex") = Some(handle);
        Ok(rx)
    }

    pub fn smtc_metadata(&self, title: &str, artist: &str) {
        if let Ok(g) = self.smtc.lock()
            && let Some(h) = g.as_ref()
        {
            h.metadata(title, artist);
        }
    }

    pub fn smtc_timeline(&self, position_secs: f64, duration_secs: f64) {
        if let Ok(g) = self.smtc.lock()
            && let Some(h) = g.as_ref()
        {
            h.timeline(position_secs, duration_secs);
        }
    }

    pub fn smtc_playing(&self, on: bool) {
        if let Ok(g) = self.smtc.lock()
            && let Some(h) = g.as_ref()
        {
            h.playing(on);
        }
    }

    /// Replaces the current track. Crossfades when the engine is already playing, the
    /// transition allows it, and both tracks share a rate; otherwise hard-opens.
    pub fn open_file(&self, path: &Path) -> Result<(), String> {
        self.open_inner(path, false)
    }

    /// A user-initiated switch (next/prev/click): the crossfade starts NOW. The smart
    /// modifier (wait for the old track's audible end) is auto-advance only, otherwise a
    /// manual next keeps playing the old song for its remaining minutes.
    pub fn open_file_immediate(&self, path: &Path) -> Result<(), String> {
        self.open_inner(path, true)
    }

    fn open_inner(&self, path: &Path, immediate: bool) -> Result<(), String> {
        let src = TrackSource::open(path)?;
        let (rate, channels, dur) = (src.rate, src.channels, src.duration_secs);
        let tr = *self.transition.lock().expect("transition mutex");
        let active = self.shared.active.load(Ordering::Relaxed);
        let b = 1 - active;
        let same_rate = rate as u64 == self.shared.rate.load(Ordering::Relaxed);

        let can_fade = self.shared.has_track.load(Ordering::Relaxed)
            && self.shared.clock.playing()
            && tr.style != Style::Gapless
            && tr.seconds > 0.0
            && same_rate;
        eprintln!(
            "engine: open_file {} rate={rate} ch={channels} dur={dur:.1} fade={can_fade} immediate={immediate}",
            path.display()
        );

        if can_fade {
            self.load_into_slot(b, Box::new(src))?;
            let clock_frames = self.shared.clock.frames();
            let total_frames = (tr.seconds * rate as f64).round() as u64;
            let start_frame = if immediate {
                clock_frames // crossfade right now, no audible-end wait
            } else if tr.smart_switch {
                u64::MAX // armed on the AudibleEnd event (auto-advance only)
            } else {
                let lead = (dur - self.position_secs() - tr.seconds).max(0.0);
                clock_frames + (lead * rate as f64).round() as u64
            };
            let smart = vec![SmartFadeState::new(0.95, 0.02); channels];
            *self.shared.fade.lock().expect("fade mutex") = Some(FadeArmed {
                b_slot: b,
                start_frame,
                total_frames,
                style: tr.style,
                smart,
            });
        } else {
            // Hard open on the active slot (first track, paused, gapless style, rate change).
            self.shared.feed_reset(active);
            self.shared.clock.reset();
            self.shared.clock.set_playing(true);
            self.shared.rate.store(rate as u64, Ordering::Relaxed);
            self.shared
                .channels
                .store(channels as u64, Ordering::Relaxed);
            self.send_cmd(active, DecodeCmd::Start(Box::new(src)))?;
            self.rebuild_stream(rate, channels as u16)?;
        }
        self.shared.has_track.store(true, Ordering::Relaxed);
        *self.duration_secs.lock().expect("duration mutex") = dur;
        Ok(())
    }

    /// The active slot hit its trailing-silence run: start the armed smart-switch fade now.
    pub fn audible_end(&self) {
        if let Ok(mut fade) = self.shared.fade.lock()
            && let Some(f) = fade.as_mut()
            && f.start_frame == u64::MAX
        {
            f.start_frame = self.shared.clock.frames();
        }
    }

    /// Replaces the transition config (applies to the NEXT open, never a running fade).
    pub fn set_transition(&self, t: Transition) {
        *self.transition.lock().expect("transition mutex") = t;
    }

    // ---------- transport ----------

    pub fn play(&self) {
        self.shared.clock.set_playing(true);
        if let Ok(slot) = self.stream.lock()
            && let Some(s) = slot.as_ref()
        {
            let _ = s.play();
        }
    }

    pub fn pause(&self) {
        self.shared.clock.set_playing(false);
        if let Ok(slot) = self.stream.lock()
            && let Some(s) = slot.as_ref()
        {
            let _ = s.pause();
        }
    }

    pub fn playing(&self) -> bool {
        self.shared.clock.playing()
    }

    pub fn seek_secs(&self, secs: f64) {
        // A seek cancels any armed fade: the fade math no longer matches the timeline.
        if let Ok(mut fade) = self.shared.fade.lock() {
            *fade = None;
        }
        let active = self.shared.active.load(Ordering::Relaxed);
        self.shared.feed_reset(active);
        self.shared.clock.reset();
        self.send_cmd(active, DecodeCmd::Seek(secs)).ok();
    }

    pub fn position_secs(&self) -> f64 {
        self.shared.clock.position_secs()
    }

    pub fn duration_secs(&self) -> f64 {
        *self.duration_secs.lock().expect("duration mutex")
    }

    /// Callback underruns since engine start (diagnostics; should stay 0 on a healthy machine).
    pub fn underrun_count(&self) -> u64 {
        self.shared.underruns.load(Ordering::Relaxed)
    }

    // ---------- gain ----------

    pub fn set_volume(&self, v: f32) {
        self.shared
            .volume
            .store(v.clamp(0., 1.).to_bits(), Ordering::Relaxed);
    }

    pub fn set_muted(&self, on: bool) {
        self.shared.muted.store(on, Ordering::Relaxed);
    }

    // ---------- devices ----------

    pub fn output_devices(&self) -> Result<Vec<dev::DeviceInfo>, String> {
        dev::output_devices()
    }

    /// Rebuilds the stream on another output device; rings, clock and decode threads survive.
    pub fn switch_device_by_name(&self, name: &str) -> Result<(), String> {
        let host = dev::host();
        let mut found = None;
        for d in host
            .output_devices()
            .map_err(|e| format!("enumerate outputs: {e}"))?
        {
            if d.to_string() == name {
                found = Some(d);
                break;
            }
        }
        let device = found.ok_or_else(|| format!("device not found: {name}"))?;
        let rate = self.shared.rate.load(Ordering::Relaxed) as u32;
        let channels = self.shared.channels.load(Ordering::Relaxed) as u16;
        eprintln!("engine: switching output to {name} ({rate} Hz, {channels} ch)");
        if let Ok(mut picked) = self.shared.device.lock() {
            *picked = Some(name.to_string());
        }
        let new_stream = open_stream_at(&device, Arc::clone(&self.shared), rate, channels)?;
        // Drop the old stream AFTER the new one is live: WASAPI keeps rendering through
        // the old render client until its Stream value drops, so a gapless handover
        // swaps the slot while both are briefly open.
        let old = self
            .stream
            .lock()
            .map(|mut slot| slot.replace(new_stream))
            .map_err(|_| "stream slot poisoned".to_string())?;
        drop(old);
        Ok(())
    }

    fn rebuild_stream(&self, rate: u32, channels: u16) -> Result<(), String> {
        let picked = self.shared.device.lock().ok().and_then(|d| d.clone());
        let device = match picked {
            Some(name) => dev::host()
                .output_devices()
                .map_err(|e| format!("enumerate outputs: {e}"))?
                .into_iter()
                .find(|d| d.to_string() == name)
                .ok_or_else(|| format!("picked device missing: {name}"))?,
            None => dev::default_device()?,
        };
        let new_stream = open_stream_at(&device, Arc::clone(&self.shared), rate, channels)?;
        if let Ok(mut slot) = self.stream.lock() {
            *slot = Some(new_stream);
        }
        Ok(())
    }

    fn load_into_slot(&self, slot: usize, src: Box<TrackSource>) -> Result<(), String> {
        self.send_cmd(slot, DecodeCmd::Start(src))
    }

    fn send_cmd(&self, slot: usize, cmd: DecodeCmd) -> Result<(), String> {
        let guard = self.slots.lock().expect("slots mutex");
        guard[slot]
            .cmd_tx
            .send(cmd)
            .map_err(|_| "decode thread gone".to_string())
    }
}

impl EngineShared {
    /// Clears one slot's ring for reuse (seek or role swap).
    fn feed_reset(&self, slot: usize) {
        self.feeds[slot].reset();
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        let guard = self.slots.lock().expect("slots mutex");
        for s in guard.iter() {
            s.cmd_tx.send(DecodeCmd::Exit).ok();
        }
        for s in guard.iter() {
            if let Some(join) = s.join.lock().expect("join mutex").take() {
                let _ = join.join();
            }
        }
    }
}

fn spawn_slot(
    id: usize,
    prod: crate::ring::ProdHandle,
    shared: Arc<EngineShared>,
    events: mpsc::Sender<Event>,
) -> Slot {
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let join = thread::Builder::new()
        .name(format!("fastube-decode-{id}"))
        .spawn(move || decode_loop(id, prod, shared, cmd_rx, events))
        .expect("spawn decode thread");
    Slot {
        cmd_tx,
        join: Mutex::new(Some(join)),
    }
}

fn open_stream_at(
    device: &cpal::Device,
    shared: Arc<EngineShared>,
    rate: u32,
    channels: u16,
) -> Result<cpal::Stream, String> {
    let sh = Arc::clone(&shared);
    let ch = channels.max(1) as u64;
    let mut fade_scratch: Vec<f32> = Vec::new();
    dev::open_stream(device, rate, channels, move |data: &mut [f32], _info| {
        let active = sh.active.load(Ordering::Relaxed);
        sh.feeds[active].pop_into(data);
        let gain = sh.gain();

        // Fade path: blend the incoming ring over the outgoing one.
        let fade = sh.fade.try_lock().ok().and_then(|mut g| g.take());
        if let Some(mut f) = fade {
            let mut cf = sh.clock.frames();
            if cf >= f.start_frame && sh.clock.playing() {
                // Crossfade begins here: the shared clock restarts so the UI position
                // tracks the INCOMING track from 0 (the old clock kept counting across
                // the swap, showing 5:09 into a 3:12 song). Re-anchor the fade to 0.
                sh.clock.reset();
                f.start_frame = 0;
                cf = 0;
                fade_scratch.resize(data.len(), 0.0);
                sh.feeds[f.b_slot].pop_into(&mut fade_scratch);
                let ch = ch as usize;
                let t_total = f.total_frames.max(1) as f64;
                let progressed = (cf - f.start_frame) as f64 / t_total;
                let per_frame_progress = 1.0 / t_total;
                for (i, out) in data.iter_mut().enumerate() {
                    let t = (progressed + (i / ch) as f64 * per_frame_progress).clamp(0.0, 1.0);
                    let smart = &mut f.smart[i % ch];
                    let mixed = blend_frame(*out, fade_scratch[i], t, f.style, smart) * gain;
                    *out = mixed;
                }
                if progressed >= 1.0 {
                    // Fade complete: roles swap, the old ring resets for future reuse.
                    eprintln!("engine: fade complete, active -> slot {}", f.b_slot);
                    sh.active.store(f.b_slot, Ordering::Relaxed);
                    sh.feed_reset(1 - f.b_slot);
                } else {
                    // Put the fade back: it continues next callback.
                    if let Ok(mut g) = sh.fade.lock() {
                        *g = Some(f);
                    }
                }
            } else {
                // Armed but not yet triggered: keep waiting.
                if let Ok(mut g) = sh.fade.lock() {
                    *g = Some(f);
                }
            }
        } else if gain < 0.999 {
            for s in data.iter_mut() {
                *s *= gain;
            }
        }

        if sh.clock.playing() {
            let frames = data.len() as u64 / ch;
            sh.clock.add_frames(frames);
        }
    })
}

fn decode_loop(
    slot_id: usize,
    mut prod: crate::ring::ProdHandle,
    shared: Arc<EngineShared>,
    cmd_rx: mpsc::Receiver<DecodeCmd>,
    events: mpsc::Sender<Event>,
) {
    let mut track: Option<TrackSource> = None;
    let mut scratch: Vec<f32> = Vec::with_capacity(9_600);
    let mut tail = TailBuffer::new(2, crate::smart::TAIL_FRAMES);
    let mut silent_run: u64 = 0;
    let mut audible_sent = false;
    loop {
        // Command drain: blocking when idle (no track), non-blocking otherwise.
        loop {
            let msg = if track.is_none() {
                match cmd_rx.recv_timeout(Duration::from_millis(200)) {
                    Ok(m) => Some(m),
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                }
            } else {
                cmd_rx.try_recv().ok()
            };
            match msg {
                Some(DecodeCmd::Exit) => return,
                Some(DecodeCmd::Start(new_src)) => {
                    track = Some(*new_src);
                    tail.clear();
                    silent_run = 0;
                    audible_sent = false;
                }
                Some(DecodeCmd::Seek(secs)) => {
                    if let Some(t) = track.as_mut()
                        && let Err(e) = t.seek_exact(secs)
                    {
                        events.send(Event::DecodeFailed(format!("seek: {e}"))).ok();
                    }
                    tail.clear();
                    silent_run = 0;
                    audible_sent = false;
                }
                None => break,
            }
        }

        let Some(t) = track.as_mut() else {
            continue;
        };

        // Top up the ring while there is room; one packet of f32 per iteration.
        while prod.vacancy() >= scratch.capacity() / 2 {
            scratch.clear();
            match t.next_interleaved(&mut scratch) {
                Ok(true) => {
                    // Smart-switch watch: track the trailing silence run in this packet.
                    let ch = t.channels.max(1);
                    let frames = scratch.len() / ch;
                    for fidx in 0..frames {
                        let s = &scratch[fidx * ch..fidx * ch + ch];
                        if s.iter().any(|v| v.abs() > SILENCE_GATE) {
                            silent_run = 0;
                        } else {
                            silent_run += 1;
                        }
                    }
                    tail.push(&scratch);
                    if !audible_sent && silent_run * 2 > t.rate as u64 {
                        audible_sent = true;
                        if shared.active.load(Ordering::Relaxed) == slot_id {
                            events.send(Event::AudibleEnd).ok();
                        }
                    }
                    prod.push_slice(&scratch);
                }
                Ok(false) => {
                    // Source drained; the callback consumes the tail, then we report.
                    eprintln!(
                        "engine: slot {slot_id} source done at {}s (container dur {:.1}s)",
                        t.pos_seconds(),
                        t.duration_secs
                    );
                    prod.close();
                    shared.feeds[slot_id]
                        .source_done
                        .store(true, Ordering::Relaxed);
                    if shared.active.load(Ordering::Relaxed) == slot_id {
                        events.send(Event::TrackEnded).ok();
                    }
                    // Park until a new track or a seek back into this one.
                    loop {
                        match cmd_rx.recv_timeout(Duration::from_millis(200)) {
                            Ok(DecodeCmd::Exit) => return,
                            Ok(DecodeCmd::Start(new_src)) => {
                                track = Some(*new_src);
                                tail.clear();
                                silent_run = 0;
                                audible_sent = false;
                                break;
                            }
                            Ok(DecodeCmd::Seek(secs)) => {
                                if let Err(e) = t.seek_exact(secs) {
                                    events.send(Event::DecodeFailed(format!("seek: {e}"))).ok();
                                }
                                prod.reopen();
                                shared.feeds[slot_id]
                                    .source_done
                                    .store(false, Ordering::Relaxed);
                                tail.clear();
                                silent_run = 0;
                                audible_sent = false;
                                break;
                            }
                            Err(mpsc::RecvTimeoutError::Disconnected) => return,
                            Err(mpsc::RecvTimeoutError::Timeout) => {}
                        }
                    }
                    break;
                }
                Err(e) => {
                    events.send(Event::DecodeFailed(e)).ok();
                    track = None;
                    break;
                }
            }
        }
        // Ring full: brief sleep instead of spinning (a 1 s ring tops up in ~ms).
        thread::sleep(Duration::from_millis(10));
    }
}
