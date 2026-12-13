// SPSC decode-to-callback feed built on ringbuf 0.6.
//
// The decode thread owns the Prod and pushes interleaved f32; the cpal callback pops through
// a Mutex (locked only during device hot-switch rebuilds, `try_lock` on the audio thread
// keeps priority-inversion bounded). The consumption counter doubles as the clock source.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};

/// Shared between the engine handle and the audio callback.
pub struct Feed {
    cons: Arc<Mutex<HeapCons<f32>>>,
    /// Frames (per channel) consumed by the callback since the last clock reset.
    consumed_frames: AtomicU64,
    /// Set by the decode thread when the source is fully drained.
    pub source_done: AtomicBool,
    /// Underrun events observed by the callback.
    pub underruns: AtomicU64,
}

impl Feed {
    /// Capacity is expressed in seconds of stereo-equivalent samples; scaled by the caller
    /// to `secs * rate * channels`.
    pub fn new(capacity_samples: usize) -> (ProdHandle, Arc<Feed>) {
        let rb = HeapRb::<f32>::new(capacity_samples.max(2));
        let (prod, cons) = rb.split();
        let feed = Arc::new(Feed {
            cons: Arc::new(Mutex::new(cons)),
            consumed_frames: AtomicU64::new(0),
            source_done: AtomicBool::new(false),
            underruns: AtomicU64::new(0),
        });
        (
            ProdHandle {
                prod,
                open: AtomicBool::new(true),
            },
            feed,
        )
    }

    /// Drains up to `out.len()` samples; pads the rest with silence. Returns false when
    /// nothing at all was available.
    pub fn pop_into(&self, out: &mut [f32]) -> bool {
        let mut cons = match self.cons.try_lock() {
            Ok(c) => c,
            Err(_) => {
                // Device switch in progress: brief silence instead of blocking the audio thread.
                out.fill(0.0);
                return false;
            }
        };
        let mut written = 0;
        while written < out.len() {
            let n = cons.pop_slice(&mut out[written..]);
            if n == 0 {
                break;
            }
            written += n;
        }
        self.consumed_frames
            .fetch_add(written as u64, Ordering::Relaxed);
        if written < out.len() {
            out[written..].fill(0.0);
            if self.source_done.load(Ordering::Relaxed) && written == 0 {
                // True end-of-track signal for the mixer (step 3 turns this into a transition).
                self.underruns.fetch_add(1, Ordering::Relaxed);
            }
            return false;
        }
        true
    }

    pub fn consumed_frames(&self) -> u64 {
        self.consumed_frames.load(Ordering::Relaxed)
    }

    /// Clears buffered audio and the counter (seek).
    pub fn reset(&self) {
        if let Ok(mut cons) = self.cons.try_lock() {
            let _ = cons.clear();
        }
        self.consumed_frames.store(0, Ordering::Relaxed);
        self.source_done.store(false, Ordering::Relaxed);
    }
}

/// Owned by the decode thread.
pub struct ProdHandle {
    prod: HeapProd<f32>,
    /// False once the thread should stop (track replaced).
    pub open: AtomicBool,
}

impl ProdHandle {
    /// Pushes as much as fits; returns the number of samples actually pushed.
    pub fn push_slice(&mut self, src: &[f32]) -> usize {
        if !self.open.load(Ordering::Relaxed) {
            return 0;
        }
        let mut written = 0;
        while written < src.len() {
            let n = self.prod.push_slice(&src[written..]);
            if n == 0 {
                break; // ring full
            }
            written += n;
        }
        written
    }

    /// Vacancy in samples, so the decode thread can wait instead of spinning.
    pub fn vacancy(&self) -> usize {
        self.prod.vacant_len()
    }

    pub fn close(&mut self) {
        self.open.store(false, Ordering::Relaxed);
    }

    /// Re-enables pushing after a close (same track resumed past its end via seek).
    pub fn reopen(&mut self) {
        self.open.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_and_pop_round_trip() {
        let (mut prod, feed) = Feed::new(64);
        let pushed = prod.push_slice(&[0.1f32; 40]);
        assert_eq!(pushed, 40);
        feed.source_done.store(true, Ordering::Relaxed);

        // 40 real samples + 10 silence pads; partial fill reports false (underrun signal).
        // Only real samples count toward consumption (the clock's input).
        let mut out = [0f32; 50];
        assert!(!feed.pop_into(&mut out));
        assert_eq!(&out[..40], &[0.1f32; 40]);
        assert_eq!(feed.consumed_frames(), 40);

        // A fully satisfied request reports true.
        let mut full = [0f32; 8];
        assert!(!feed.pop_into(&mut full)); // ring empty + source_done: pure underrun
        prod.reopen();
        prod.push_slice(&[0.2f32; 8]);
        assert!(feed.pop_into(&mut full));
        assert_eq!(&full, &[0.2f32; 8]);
    }

    #[test]
    fn empty_and_done_reports_nothing() {
        let (mut prod, feed) = Feed::new(16);
        prod.close();
        feed.source_done.store(true, Ordering::Relaxed);
        let mut out = [0f32; 8];
        assert!(!feed.pop_into(&mut out));
        assert_eq!(feed.underruns.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn reset_clears_buffer_and_counter() {
        let (mut prod, feed) = Feed::new(32);
        prod.push_slice(&[0.5f32; 10]);
        let mut out = [0f32; 4];
        feed.pop_into(&mut out);
        assert!(feed.consumed_frames() > 0);
        feed.reset();
        assert_eq!(feed.consumed_frames(), 0);
        assert!(!feed.source_done.load(Ordering::Relaxed));
    }
}
