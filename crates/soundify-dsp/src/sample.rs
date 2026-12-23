//! Recordings that the noise source plays: short attacks and endless textures.
//!
//! Every sample is stored in several versions, each with half the harmonics of the one
//! before, so playing it faster does not alias.

use std::f64::consts::PI;
use std::sync::{Arc, LazyLock};

use realfft::num_complex::Complex32;
use realfft::RealFftPlanner;

use crate::exchange::Exchangeable;

/// Stored values per value that the contained frequencies need. Makes reading between
/// values clean.
const OVERSAMPLING: usize = 2;
/// Shorter versions are not needed: 16 octaves up is above everything.
const SHORTEST_VERSION: usize = 64;
/// Repeated values in front of and behind every version, so reading needs no wrap-around.
const GUARD_BEFORE: usize = TAPS / 2 - 1;
const GUARD_AFTER: usize = TAPS / 2 + 1;
/// Stored values that every read value is made of.
const TAPS: usize = 8;
/// Places between two stored values with exact weights.
const PLACES: usize = 256;
/// A sample that is played once fades out over this time at its end.
const END_FADE_SECONDS: f64 = 0.002;

type Weights = [[f32; TAPS]; PLACES + 1];

/// Weights for reading between stored values: a lowpass (sinc with a Kaiser window) that
/// keeps what a version contains and removes its mirror images.
static WEIGHTS: LazyLock<Weights> = LazyLock::new(|| {
    /// Shape of the window: about 60 dB of attenuation.
    const BETA: f64 = 5.6;
    let half = TAPS as f64 / 2.0;
    std::array::from_fn(|place| {
        let between = place as f64 / PLACES as f64;
        let weights: [f64; TAPS] = std::array::from_fn(|tap| {
            let x = tap as f64 - GUARD_BEFORE as f64 - between;
            let sinc = if x == 0.0 {
                1.0
            } else {
                (PI * x).sin() / (PI * x)
            };
            let inside = (1.0 - (x / half).powi(2)).max(0.0);
            sinc * bessel(BETA * inside.sqrt())
        });
        let sum: f64 = weights.iter().sum();
        weights.map(|w| (w / sum) as f32)
    })
});

/// The modified Bessel function of order zero.
fn bessel(x: f64) -> f64 {
    let mut term = 1.0;
    let mut sum = 1.0;
    for k in 1..30 {
        term *= (x / 2.0 / f64::from(k)).powi(2);
        sum += term;
    }
    sum
}

/// A stereo recording, ready for playback at any speed.
#[derive(Debug, Clone)]
pub struct Sample {
    name: String,
    sample_rate: f32,
    len: usize,
    /// Values for left and right, richest version first.
    versions: Vec<Vec<[f32; 2]>>,
}

impl Sample {
    /// Prepares a recording. If the sides differ in length, the longer one is cut; an empty
    /// one is silent. Slow and allocates: never call it on the audio thread.
    pub fn new(name: &str, sample_rate: f32, left: &[f32], right: &[f32]) -> Self {
        let given = left.len().min(right.len());
        let len = given.max(1);
        // Calculated here, so the audio thread never has to.
        LazyLock::force(&WEIGHTS);
        let mut versions = Vec::new();
        let mut planner = RealFftPlanner::<f32>::new();
        let mut spectrum = |side: &[f32]| {
            let fft = planner.plan_fft_forward(len);
            let mut input = side[..given].to_vec();
            input.resize(len, 0.0);
            let mut bins = fft.make_output_vec();
            fft.process(&mut input, &mut bins)
                .expect("the buffers were made for this transform");
            bins.iter_mut().for_each(|b| *b *= 1.0 / len as f32);
            bins
        };
        let spectra = [spectrum(left), spectrum(right)];
        let mut stored = (len * OVERSAMPLING).next_multiple_of(2);
        loop {
            let [left, right] = [0, 1].map(|side| {
                let transform = planner.plan_fft_inverse(stored);
                let mut bins = transform.make_input_vec();
                let kept = stored / (2 * OVERSAMPLING) + 1;
                for (to, from) in bins.iter_mut().zip(&spectra[side]).take(kept) {
                    *to = *from;
                }
                // Both must be real for the transform.
                bins[0].im = 0.0;
                bins[stored / 2] = Complex32::default();
                let mut out = transform.make_output_vec();
                transform
                    .process(&mut bins, &mut out)
                    .expect("the buffers were made for this transform");
                out
            });
            let at = |i: usize| [left[i % stored], right[i % stored]];
            // Whole lengths added, so that the first index is not negative.
            let first = stored * TAPS - GUARD_BEFORE;
            let last = stored * (TAPS + 1) + GUARD_AFTER;
            versions.push((first..last).map(at).collect());
            if stored / 2 < SHORTEST_VERSION {
                break;
            }
            stored = (stored / 2).next_multiple_of(2);
        }
        Self {
            name: name.to_owned(),
            sample_rate,
            len,
            versions,
        }
    }

    /// Display name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Speed at which it sounds as recorded: the part of the whole sample per value of the
    /// output.
    pub(crate) fn natural_speed(&self, output_rate: f32) -> f64 {
        f64::from(self.sample_rate / output_rate) / self.len as f64
    }

    /// The richest version that does not alias at this speed.
    pub(crate) fn view(&self, speed: f64) -> SampleView<'_> {
        let fits = |v: &&Vec<[f32; 2]>| {
            // The margin is for rounding.
            speed * stored(v) as f64 <= OVERSAMPLING as f64 * 1.000_001
        };
        let version = self.versions.iter().find(fits);
        SampleView {
            // Even faster than the shortest version allows: silence.
            values: version.map_or(&[], |v| v),
            fade: (self.len as f64 / (END_FADE_SECONDS * f64::from(self.sample_rate))) as f32,
        }
    }
}

fn stored(version: &[[f32; 2]]) -> usize {
    version.len().saturating_sub(GUARD_BEFORE + GUARD_AFTER)
}

/// One version of a sample, ready to be read.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SampleView<'a> {
    values: &'a [[f32; 2]],
    /// How much steeper than the sample's length the fade at the end is.
    fade: f32,
}

impl SampleView<'_> {
    /// Both sides at `phase`, from 0 (start) to 1 (end).
    #[inline]
    pub fn read(&self, phase: f64) -> [f32; 2] {
        let place = phase * stored(self.values) as f64;
        let index = place as usize;
        let between = (place - index as f64) as f32 * PLACES as f32;
        // Rounding can reach the very end.
        let row = (between as usize).min(PLACES - 1);
        let mix = between - row as f32;
        let (Some(near), Some([low, high])) = (
            self.values
                .get(index..)
                .and_then(|v| v.first_chunk::<TAPS>()),
            WEIGHTS.get(row..).and_then(|w| w.first_chunk::<2>()),
        ) else {
            return [0.0; 2];
        };
        let mut sum = [0.0; 2];
        for ([left, right], (low, high)) in near.iter().zip(low.iter().zip(high)) {
            let weight = low + (high - low) * mix;
            sum[0] += left * weight;
            sum[1] += right * weight;
        }
        sum
    }

    /// Gain of the fade at the end of a sample that is played once.
    #[inline]
    pub fn end_gain(&self, phase: f64) -> f32 {
        ((1.0 - phase) as f32 * self.fade).clamp(0.0, 1.0)
    }
}

/// The user's own sample, if there is one.
pub type OwnSampleSlot = [Option<Arc<Sample>>; 1];

/// Names a sample in [`Samples`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SampleRef {
    BuiltIn(usize),
    Own { revision: u32 },
}

/// Built-in samples and the user's own one.
#[derive(Debug, Clone)]
pub(crate) struct Samples {
    library: Arc<[Sample]>,
    own: Exchangeable<Sample>,
}

impl Samples {
    pub fn new(library: Arc<[Sample]>) -> Self {
        Self {
            library,
            own: Exchangeable::default(),
        }
    }

    /// See [`Exchangeable::set`].
    pub fn set_own(&mut self, sample: &OwnSampleSlot) -> bool {
        let [sample] = sample;
        self.own.set(sample)
    }

    /// The newest own sample.
    pub fn own(&self) -> Option<SampleRef> {
        let revision = self.own.newest()?;
        Some(SampleRef::Own { revision })
    }

    pub fn get(&self, sample: SampleRef) -> Option<&Sample> {
        match sample {
            SampleRef::BuiltIn(index) => self.library.get(index),
            SampleRef::Own { revision } => self.own.at(revision),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn sine(cycles: f32, len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| (i as f32 / len as f32 * cycles * TAU).sin())
            .collect()
    }

    #[test]
    fn a_sample_keeps_its_shape_and_its_sides() {
        for len in [100, 1_001, 4_410] {
            let (left, right) = (sine(5.0, len), sine(3.0, len));
            let sample = Sample::new("s", 44_100.0, &left, &right);
            let view = sample.view(sample.natural_speed(44_100.0));
            for i in 0..len {
                let [l, r] = view.read(i as f64 / len as f64);
                assert!((l - left[i]).abs() < 0.01, "{len} {i}: {l} {}", left[i]);
                assert!((r - right[i]).abs() < 0.01);
            }
        }
    }

    #[test]
    fn fast_playback_leaves_out_what_would_alias() {
        // 15 kHz at 44.1 kHz; an octave up is above half the sample rate.
        let high = sine(1_500.0, 4_410);
        let sample = Sample::new("s", 44_100.0, &high, &high);
        let speed = sample.natural_speed(44_100.0);
        let loudest = |speed: f64| {
            let view = sample.view(speed);
            (0..1_000).fold(0.0_f32, |p, i| {
                p.max(view.read(i as f64 * 0.000_937)[0].abs())
            })
        };
        assert!(loudest(speed) > 0.8);
        assert!(loudest(2.0 * speed) < 1.0e-3);
        assert_eq!(loudest(1.0e9), 0.0);
    }

    #[test]
    fn an_empty_sample_is_silent() {
        let sample = Sample::new("s", 44_100.0, &[], &[1.0]);
        assert_eq!(sample.view(0.001).read(0.5), [0.0; 2]);
    }
}
