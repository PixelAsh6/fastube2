// Smart-switch anchor: find where the music ACTUALLY ends, so the fade starts at the last
// audible sample instead of duration-minus-secs (container durations overshoot on mp3/aac
// encoder delay; symphonia does not publicly compensate, and the overshoot is silence).
//
// Scans the tail of the decoded stream backward for the last sample above the silence
// threshold; runs on the decode thread as the track drains. Pure module - the engine wires it.

/// Samples per channel to keep in the tail buffer for the scan (about 10 s at 48 kHz).
pub const TAIL_FRAMES: usize = 48_000 * 10;

/// Default silence gate: anything quieter than this is "not music".
pub const SILENCE_GATE: f32 = 0.001;

/// Rolling tail of decoded frames (interleaved), capped at `capacity_frames` frames worth of
/// samples. `push` is cheap (draining into it costs nothing extra; old frames fall off).
pub struct TailBuffer {
    samples: Vec<f32>,
    channels: usize,
    capacity_samples: usize,
    /// true when the buffer already wrapped at least once (front is not the stream start).
    wrapped: bool,
}

impl TailBuffer {
    pub fn new(channels: usize, capacity_frames: usize) -> Self {
        Self {
            samples: Vec::with_capacity(capacity_frames * channels),
            channels: channels.max(1),
            capacity_samples: capacity_frames * channels,
            wrapped: false,
        }
    }

    pub fn push(&mut self, interleaved: &[f32]) {
        let cap = self.capacity_samples;
        if cap == 0 {
            return;
        }
        self.samples.extend_from_slice(interleaved);
        if self.samples.len() > cap {
            let overflow = self.samples.len() - cap;
            self.samples.drain(0..overflow);
            self.wrapped = true;
        }
    }

    pub fn clear(&mut self) {
        self.samples.clear();
        self.wrapped = false;
    }

    /// Last frame index (relative to the END of the stream) whose absolute sample exceeds the
    /// gate. Returns None if the whole tail is silence.
    pub fn last_audible_frame(&self, gate: f32) -> Option<usize> {
        let ch = self.channels;
        let frames = self.samples.len() / ch;
        for back in 0..frames {
            let f = frames - 1 - back;
            if self.samples[f * ch..f * ch + ch]
                .iter()
                .any(|s| s.abs() > gate)
            {
                return Some(back);
            }
        }
        None
    }

    /// Seconds (relative to the end of the buffered tail) of the last audible frame, or None.
    pub fn tail_anchor_secs(&self, rate: u32, gate: f32) -> Option<f64> {
        self.last_audible_frame(gate)
            .map(|back| back as f64 / rate.max(1) as f64)
    }

    pub fn len_secs(&self, rate: u32) -> f64 {
        (self.samples.len() / self.channels) as f64 / rate.max(1) as f64
    }

    pub fn wrapped(&self) -> bool {
        self.wrapped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchor_finds_last_audible_sample() {
        let mut tail = TailBuffer::new(2, 1000);
        // 900 silent frames then 100 audible frames, decaying to silence over the last 40.
        let mut data = vec![0.0f32; 900 * 2];
        for f in 900..1000 {
            let amp = if f < 960 { 0.5 } else { 0.0001 };
            data.extend_from_slice(&[amp, amp]);
        }
        tail.push(&data);
        // Last audible frame is 40 frames from the end (frames 960..999 are silent).
        assert_eq!(tail.last_audible_frame(SILENCE_GATE), Some(40));
        let anchor = tail.tail_anchor_secs(1000, SILENCE_GATE).unwrap();
        assert!((anchor - 0.04).abs() < 1e-9, "anchor={anchor}");
    }

    #[test]
    fn all_silence_gives_no_anchor() {
        let mut tail = TailBuffer::new(1, 100);
        tail.push(&vec![0.0f32; 100]);
        assert!(tail.tail_anchor_secs(100, SILENCE_GATE).is_none());
    }

    #[test]
    fn buffer_wraps_and_keeps_last_capacity() {
        let mut tail = TailBuffer::new(1, 10);
        tail.push(&[0.5f32; 3]);
        tail.push(&[0.9f32; 20]);
        // Only the last 10 samples survive.
        assert_eq!(tail.samples.len(), 10);
        assert!(tail.wrapped());
        assert!(tail.tail_anchor_secs(10, SILENCE_GATE).is_some());
    }

    #[test]
    fn clear_resets() {
        let mut tail = TailBuffer::new(2, 100);
        tail.push(&[0.5f32; 20]);
        tail.clear();
        assert_eq!(tail.samples.len(), 0);
        assert!(!tail.wrapped());
        assert!(tail.tail_anchor_secs(48_000, SILENCE_GATE).is_none());
    }
}
