//! The newest samples of the output, for displays.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// How many samples are kept.
pub const SCOPE_LEN: usize = 4096;

/// A ring that the audio thread writes and the interface reads. A reader may get a few
/// samples of the next block at the seam, which a display does not show.
#[derive(Debug)]
pub struct Scope {
    samples: [AtomicU32; SCOPE_LEN],
    /// Place of the next sample.
    next: AtomicUsize,
    /// Samples per second (`f32` bits).
    rate: AtomicU32,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            samples: [const { AtomicU32::new(0) }; SCOPE_LEN],
            next: AtomicUsize::new(0),
            rate: AtomicU32::new(48_000.0_f32.to_bits()),
        }
    }
}

impl Scope {
    /// Audio thread: adds the middle of both sides.
    pub(crate) fn write(&self, left: &[f32], right: &[f32]) {
        let mut next = self.next.load(Ordering::Relaxed);
        for (l, r) in left.iter().zip(right) {
            if let Some(place) = self.samples.get(next % SCOPE_LEN) {
                place.store((0.5 * (l + r)).to_bits(), Ordering::Relaxed);
            }
            next = (next + 1) % SCOPE_LEN;
        }
        self.next.store(next, Ordering::Release);
    }

    pub(crate) fn set_rate(&self, rate: f32) {
        self.rate.store(rate.to_bits(), Ordering::Relaxed);
    }

    /// Samples per second.
    pub fn rate(&self) -> f32 {
        f32::from_bits(self.rate.load(Ordering::Relaxed))
    }

    /// Interface: the newest samples, oldest first.
    pub fn read(&self, to: &mut [f32; SCOPE_LEN]) {
        let next = self.next.load(Ordering::Acquire);
        for (i, sample) in to.iter_mut().enumerate() {
            let bits = self.samples[(next + i) % SCOPE_LEN].load(Ordering::Relaxed);
            *sample = f32::from_bits(bits);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_samples_come_back_in_order() {
        let scope = Scope::default();
        let mut count = 0.0;
        for len in [1, 300, 4096, 5000, 77] {
            let block: Vec<f32> = (0..len).map(|i| count + i as f32).collect();
            count += len as f32;
            scope.write(&block, &block);
        }
        let mut read = [0.0; SCOPE_LEN];
        scope.read(&mut read);
        assert_eq!(read[SCOPE_LEN - 1], count - 1.0);
        assert!(read.windows(2).all(|w| w[1] == w[0] + 1.0));
    }
}
