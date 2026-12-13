// AudioEngine facade: one output stream, one long-lived decode thread, a command channel.
//
// Threading: the UI thread owns the handle; a decode thread (alive for the engine's lifetime)
// owns the ring producer and the open TrackSource; the cpal callback pops from the ring and
// applies software volume; the clock counts frames the callback consumed. Seek and track
// changes go through the decode channel so all decoder state stays on one thread.
//
// Rate model: the stream is rebuilt at the TRACK rate/channels on every track change; WASAPI
// shared mode (AUTOCONVERTPCM) converts to the device mix rate for us. This keeps the ring
// format identical to the stream format, so no resampler is needed in the hot path. Device
// hot-switch rebuilds the stream at the current track rate; ring and clock survive.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cpal::traits::{HostTrait, StreamTrait};

use crate::clock::PositionClock;
use crate::decode::TrackSource;
use crate::device as dev;
use crate::ring::Feed;

pub enum Event {
    /// The source drained and the buffered audio was consumed.
    TrackEnded,
    DecodeFailed(String),
}

enum DecodeCmd {
    Start(Box<TrackSource>),
    Seek(f64),
    Exit,
}

struct EngineShared {
    feed: Arc<Feed>,
    clock: PositionClock,
    volume: AtomicU32, // f32 bits, 0..1
    muted: AtomicBool,
    channels: AtomicU64,
    rate: AtomicU64,
    underruns: AtomicU64,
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

pub struct AudioEngine {
    shared: Arc<EngineShared>,
    cmd_tx: Mutex<mpsc::Sender<DecodeCmd>>,
    join: Mutex<Option<JoinHandle<()>>>,
    stream: Mutex<Option<cpal::Stream>>,
    duration_secs: Mutex<f64>,
}

impl AudioEngine {
    /// Creates the engine (default device, silent until a track opens) and the event
    /// receiver for the UI.
    pub fn new() -> Result<(Self, mpsc::Receiver<Event>), String> {
        let device = dev::default_device()?;
        let (rate, channels, _fmt) = dev::default_output_format(&device)?;
        let (events_tx, events_rx) = mpsc::channel();

        let capacity = (rate as usize * channels as usize).max(9_600);
        let (prod, feed) = Feed::new(capacity);

        let shared = Arc::new(EngineShared {
            feed,
            clock: PositionClock::new(),
            volume: AtomicU32::new(1.0f32.to_bits()),
            muted: AtomicBool::new(false),
            channels: AtomicU64::new(channels as u64),
            rate: AtomicU64::new(rate as u64),
            underruns: AtomicU64::new(0),
        });
        shared.clock.set_rate(rate);

        let (cmd_tx, cmd_rx) = mpsc::channel();
        let join = spawn_decode_thread(prod, Arc::clone(&shared), cmd_rx, events_tx.clone());

        let stream = open_stream_at(&device, Arc::clone(&shared), rate, channels)?;
        let engine = Self {
            shared,
            cmd_tx: Mutex::new(cmd_tx),
            join: Mutex::new(Some(join)),
            stream: Mutex::new(Some(stream)),
            duration_secs: Mutex::new(0.0),
        };
        Ok((engine, events_rx))
    }

    /// Replaces the current track and starts playing it.
    pub fn open_file(&self, path: &Path) -> Result<(), String> {
        let src = TrackSource::open(path)?;
        let (rate, channels, dur) = (src.rate, src.channels, src.duration_secs);
        *self.duration_secs.lock().expect("duration mutex") = dur;
        self.shared.feed.reset();
        self.shared.clock.set_rate(rate);
        self.shared.clock.reset();
        self.shared.clock.set_playing(true);
        self.shared.rate.store(rate as u64, Ordering::Relaxed);
        self.shared
            .channels
            .store(channels as u64, Ordering::Relaxed);
        self.cmd_tx
            .lock()
            .expect("cmd mutex")
            .send(DecodeCmd::Start(Box::new(src)))
            .map_err(|_| "decode thread gone".to_string())?;
        self.rebuild_stream(rate, channels as u16)?;
        Ok(())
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
        self.shared.feed.reset();
        self.shared.clock.reset();
        self.cmd_tx
            .lock()
            .expect("cmd mutex")
            .send(DecodeCmd::Seek(secs))
            .ok();
    }

    pub fn position_secs(&self) -> f64 {
        self.shared.clock.position_secs()
    }

    pub fn duration_secs(&self) -> f64 {
        *self.duration_secs.lock().expect("duration mutex")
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

    /// Rebuilds the stream on another output device; ring, clock and decode thread survive.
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
        let new_stream = open_stream_at(&device, Arc::clone(&self.shared), rate, channels)?;
        if let Ok(mut slot) = self.stream.lock() {
            *slot = Some(new_stream); // old stream drops (WASAPI stops it); ring untouched
        }
        Ok(())
    }

    /// Drops and reopens the stream at the given rate/channels on the default device.
    fn rebuild_stream(&self, rate: u32, channels: u16) -> Result<(), String> {
        let device = dev::default_device()?;
        let new_stream = open_stream_at(&device, Arc::clone(&self.shared), rate, channels)?;
        if let Ok(mut slot) = self.stream.lock() {
            *slot = Some(new_stream);
        }
        Ok(())
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.cmd_tx
            .lock()
            .expect("cmd mutex")
            .send(DecodeCmd::Exit)
            .ok();
        if let Some(join) = self.join.lock().expect("join mutex").take() {
            let _ = join.join();
        }
    }
}

fn open_stream_at(
    device: &cpal::Device,
    shared: Arc<EngineShared>,
    rate: u32,
    channels: u16,
) -> Result<cpal::Stream, String> {
    let sh = Arc::clone(&shared);
    dev::open_stream(device, rate, channels, move |data: &mut [f32], _info| {
        let drained = sh.feed.pop_into(data);
        let gain = sh.gain();
        if gain < 0.999 {
            for s in data.iter_mut() {
                *s *= gain;
            }
        }
        if !drained && sh.clock.playing() && !sh.feed.source_done.load(Ordering::Relaxed) {
            sh.underruns.fetch_add(1, Ordering::Relaxed);
        }
        let frames = data.len() as u64 / sh.channels.load(Ordering::Relaxed).max(1);
        sh.clock.add_frames(frames);
    })
}

fn spawn_decode_thread(
    prod: crate::ring::ProdHandle,
    shared: Arc<EngineShared>,
    cmd_rx: mpsc::Receiver<DecodeCmd>,
    events: mpsc::Sender<Event>,
) -> JoinHandle<()> {
    thread::Builder::new()
        .name("fastube-decode".into())
        .spawn(move || decode_loop(prod, shared, cmd_rx, events))
        .expect("spawn decode thread")
}

fn decode_loop(
    mut prod: crate::ring::ProdHandle,
    shared: Arc<EngineShared>,
    cmd_rx: mpsc::Receiver<DecodeCmd>,
    events: mpsc::Sender<Event>,
) {
    let mut track: Option<TrackSource> = None;
    let mut scratch: Vec<f32> = Vec::with_capacity(9_600);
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
                Some(DecodeCmd::Start(new_src)) => track = Some(*new_src),
                Some(DecodeCmd::Seek(secs)) => {
                    if let Some(t) = track.as_mut()
                        && let Err(e) = t.seek_exact(secs)
                    {
                        events.send(Event::DecodeFailed(format!("seek: {e}"))).ok();
                    }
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
                    prod.push_slice(&scratch);
                }
                Ok(false) => {
                    // Source drained; the callback consumes the tail, then we report.
                    prod.close();
                    shared.feed.source_done.store(true, Ordering::Relaxed);
                    events.send(Event::TrackEnded).ok();
                    // Park until a new track or a seek back into this one.
                    loop {
                        match cmd_rx.recv_timeout(Duration::from_millis(200)) {
                            Ok(DecodeCmd::Exit) => return,
                            Ok(DecodeCmd::Start(new_src)) => {
                                track = Some(*new_src);
                                break;
                            }
                            Ok(DecodeCmd::Seek(secs)) => {
                                if let Err(e) = t.seek_exact(secs) {
                                    events.send(Event::DecodeFailed(format!("seek: {e}"))).ok();
                                }
                                // Re-open the producer for the same track.
                                prod.reopen();
                                shared.feed.source_done.store(false, Ordering::Relaxed);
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
