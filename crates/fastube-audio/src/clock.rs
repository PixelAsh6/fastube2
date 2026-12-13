// Position clock: frame counter consumed by the callback, divided by rate. Well within the
// 50 ms budget (resolution = one callback buffer) and it cannot drift from the audio.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub struct PositionClock {
    frames: AtomicU64,
    rate: AtomicU64,
    playing: AtomicBool,
}

impl PositionClock {
    pub fn new() -> Self {
        Self {
            frames: AtomicU64::new(0),
            rate: AtomicU64::new(48_000),
            playing: AtomicBool::new(false),
        }
    }

    pub fn set_rate(&self, rate: u32) {
        self.rate.store(rate as u64, Ordering::Relaxed);
    }

    /// Called by the callback-feeding path (or the mixer) with newly consumed frames.
    pub fn add_frames(&self, n: u64) {
        self.frames.fetch_add(n, Ordering::Relaxed);
    }

    pub fn reset(&self) {
        self.frames.store(0, Ordering::Relaxed);
    }

    pub fn set_playing(&self, on: bool) {
        self.playing.store(on, Ordering::Relaxed);
    }

    pub fn playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }

    pub fn position_secs(&self) -> f64 {
        self.frames.load(Ordering::Relaxed) as f64 / self.rate.load(Ordering::Relaxed) as f64
    }

    /// Raw consumed-frame counter (fade scheduling input).
    pub fn frames(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }
}

impl Default for PositionClock {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_tracks_frames_at_rate() {
        let clock = PositionClock::new();
        clock.set_rate(48_000);
        clock.add_frames(48_000);
        clock.add_frames(24_000);
        assert!((clock.position_secs() - 1.5).abs() < 1e-9);
        clock.reset();
        assert_eq!(clock.position_secs(), 0.0);
    }

    #[test]
    fn playing_flag_roundtrip() {
        let clock = PositionClock::new();
        assert!(!clock.playing());
        clock.set_playing(true);
        assert!(clock.playing());
    }
}
