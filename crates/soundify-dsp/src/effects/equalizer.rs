//! Equalizer with two bands.

use super::parts::{Filter, FilterShape, Time};
use super::{Effect, EffectSettings};
use crate::oscillator::StereoBlock;

/// Names of what a band can be. The first is a low shelf in the low band and a high shelf in
/// the high one, the last cuts off everything beyond. The order is part of saved sounds:
/// never reorder.
pub const BAND_TYPES: [&str; 3] = ["Shelf", "Peak", "Cut"];
/// Quality at both ends of the knob.
const QUALITY: (f32, f32) = (0.4, 10.0);

/// Settings of one band.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandSettings {
    /// Index into [`BAND_TYPES`]; the last one for unknown ones.
    pub kind: usize,
    /// In Hertz.
    pub frequency: f32,
    /// How narrow it is, 0 to 1.
    pub quality: f32,
    /// Linear. A cut has none.
    pub gain: f32,
}

/// Settings of the equalizer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EqualizerSettings {
    /// The low and the high band.
    pub bands: [BandSettings; 2],
}

/// The effect.
#[derive(Debug, Clone, Copy, Default)]
pub struct Equalizer {
    filters: [Filter; 2],
}

fn shape(which: usize, s: &BandSettings, rate: f32) -> FilterShape {
    let (low, high) = QUALITY;
    let quality = low * (high / low).powf(s.quality);
    let (hz, gain) = (s.frequency, s.gain);
    match (s.kind, which) {
        (0, 0) => FilterShape::low_shelf(hz, quality, gain, rate),
        (0, _) => FilterShape::high_shelf(hz, quality, gain, rate),
        (1, _) => FilterShape::bell(hz, quality, gain, rate),
        (_, 0) => FilterShape::high_pass(hz, quality, rate),
        _ => FilterShape::low_pass(hz, quality, rate),
    }
}

impl Effect for Equalizer {
    fn process(&mut self, settings: &EffectSettings, block: &mut StereoBlock, time: &Time) {
        let bands = self.filters.iter_mut().zip(&settings.equalizer.bands);
        for (which, (filter, s)) in bands.enumerate() {
            filter.follow(&shape(which, s, time.sample_rate), time);
        }
        let [left, right] = block;
        for (l, r) in left.iter_mut().zip(right).take(time.len) {
            let [low, high] = &mut self.filters;
            [*l, *r] = high.run(low.run([*l, *r]));
        }
    }

    fn clear(&mut self) {
        self.filters.iter_mut().for_each(Filter::clear);
    }
}
