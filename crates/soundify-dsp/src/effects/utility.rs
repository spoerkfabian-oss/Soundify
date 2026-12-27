//! Utility: loudness, place, width and the simple things a mix needs.

use super::parts::{Filter, FilterShape, Glide, Time, FLAT};
use super::{Effect, EffectSettings};
use crate::oscillator::StereoBlock;

/// At this frequency and below, the low tones keep their width.
const NO_BASS: f32 = 20.5;

/// Settings of the utility.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UtilitySettings {
    /// Linear.
    pub gain: f32,
    /// -1 is left, 1 right.
    pub pan: f32,
    /// 0 is mono, 1 as it comes in, 2 twice as wide.
    pub width: f32,
    /// Tones below this many Hertz become mono; 20 for none.
    pub bass_mono: f32,
    /// Turn the wave of a side upside down.
    pub invert: [bool; 2],
}

/// The effect.
#[derive(Debug, Clone, Default)]
pub struct Utility {
    gains: [Glide; 2],
    width: Glide,
    /// Share of the sides that has lost its low tones.
    bass: Glide,
    low_cut: Filter,
}

impl Effect for Utility {
    fn process(&mut self, settings: &EffectSettings, block: &mut StereoBlock, time: &Time) {
        let s = &settings.utility;
        // In the middle both sides are as loud as they come in.
        let pans = [(1.0 - s.pan).min(1.0), (1.0 + s.pan).min(1.0)];
        for ((gain, pan), invert) in self.gains.iter_mut().zip(pans).zip(s.invert) {
            let sign = if invert { -1.0 } else { 1.0 };
            gain.follow(sign * pan * s.gain, time);
        }
        self.width.follow(s.width, time);
        let bass = if s.bass_mono > NO_BASS { 1.0 } else { 0.0 };
        self.bass.follow(bass, time);
        let shape = FilterShape::high_pass(s.bass_mono, FLAT, time.sample_rate);
        self.low_cut.follow(&shape, time);
        let [left, right] = block;
        for (l, r) in left.iter_mut().zip(right).take(time.len) {
            let (middle, side) = (0.5 * (*l + *r), 0.5 * (*l - *r));
            let [thin, _] = self.low_cut.run([side; 2]);
            let side = (side + (thin - side) * self.bass.next()) * self.width.next();
            let [left_gain, right_gain] = self.gains.each_mut().map(Glide::next);
            *l = left_gain * (middle + side);
            *r = right_gain * (middle - side);
        }
    }

    fn clear(&mut self) {
        self.low_cut.clear();
    }
}
