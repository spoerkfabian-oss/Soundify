//! Recordings, prepared for playing at any pitch without aliasing.

use realfft::num_complex::Complex32;
use realfft::RealFftPlanner;

/// Longest recording in seconds; the rest is cut.
pub const MAX_SAMPLE_SECONDS: f32 = 30.0;
/// Silence around every level, so that reading at the edges needs no decisions.
const GUARD: usize = 4;
/// Shortest level.
const MIN_LEN: usize = 64;

/// A stereo recording. Like a wavetable it is stored several times: every level has half the
/// harmonics of the one before, and twice as many samples as it needs, so that reading between
/// them stays clean.
#[derive(Debug, Clone)]
pub struct Sample {
    /// Length of the recording in its own samples.
    len: usize,
    rate: f32,
    levels: Vec<Vec<[f32; 2]>>,
}

impl Sample {
    /// Prepares a recording with `rate` samples per second. Allocates and is slow: never call
    /// it on the audio thread.
    pub fn new(sound: &[[f32; 2]], rate: f32) -> Self {
        let rate = if rate.is_finite() {
            rate.clamp(1_000.0, 400_000.0)
        } else {
            48_000.0
        };
        let len = sound.len().min((MAX_SAMPLE_SECONDS * rate) as usize);
        // A little silence at the end, because the transform joins the ends; and a length that
        // is quick to transform and to halve.
        let padded = (len + 256).next_multiple_of(4_096);
        let mut planner = RealFftPlanner::<f32>::new();
        let forward = planner.plan_fft_forward(padded);
        let spectra = [0, 1].map(|side| {
            let mut input = vec![0.0; padded];
            for (to, from) in input.iter_mut().zip(&sound[..len]) {
                *to = if from[side].is_finite() { from[side] } else { 0.0 };
            }
            let mut bins = forward.make_output_vec();
            forward
                .process(&mut input, &mut bins)
                .expect("the buffers were made for this transform");
            bins
        });
        let mut levels = Vec::new();
        let mut level_len = 2 * padded;
        while level_len >= MIN_LEN && levels.len() < 12 {
            let inverse = planner.plan_fft_inverse(level_len);
            let mut level = vec![[0.0; 2]; level_len + 2 * GUARD];
            for (side, spectrum) in spectra.iter().enumerate() {
                let mut bins = inverse.make_input_vec();
                let kept = level_len / 4;
                for (k, (to, from)) in bins.iter_mut().zip(spectrum).take(kept).enumerate() {
                    // The top harmonics fade out, or edges would ring.
                    let above = (k as f32 / kept as f32 - 0.9).max(0.0) * 10.0;
                    let fade = 0.5 + 0.5 * (std::f32::consts::PI * above).cos();
                    *to = *from * Complex32::new(fade / padded as f32, 0.0);
                }
                let mut out = inverse.make_output_vec();
                inverse
                    .process(&mut bins, &mut out)
                    .expect("the buffers were made for this transform");
                for (to, from) in level[GUARD..].iter_mut().zip(out) {
                    to[side] = from;
                }
            }
            levels.push(level);
            level_len /= 2;
        }
        Self { len, rate, levels }
    }

    /// Length in samples of the recording.
    pub fn len(&self) -> usize {
        self.len
    }

    /// True without any sound.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Samples of the recording per second.
    pub fn rate(&self) -> f32 {
        self.rate
    }

    /// The level for reading with `speed` samples of the recording per sample at the normal
    /// rate, if the output is computed at the double rate.
    pub(crate) fn level(&self, speed: f32) -> LevelView<'_> {
        /// Highest tone in cycles per sample. Above 1 it folds back at the double rate, but
        /// lands where the filter removes it.
        const HIGHEST: f32 = 1.35;
        let last = self.levels.len().saturating_sub(1);
        let mut number = 0;
        let mut top = 0.5 * speed.abs();
        while top > HIGHEST && number < last {
            top *= 0.5;
            number += 1;
        }
        LevelView {
            samples: self.levels.get(number).map_or(&[], Vec::as_slice),
            scale: 2.0 / (1_u32 << number) as f64,
            // Even the richest level cannot save a tone that is still too high.
            audible: if top > HIGHEST { 0.0 } else { 1.0 },
        }
    }
}

/// One level, read at places counted in samples of the recording.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LevelView<'a> {
    samples: &'a [[f32; 2]],
    scale: f64,
    audible: f32,
}

impl LevelView<'_> {
    /// The sound at a place, silence outside of the recording.
    #[inline]
    pub fn read(&self, place: f64) -> [f32; 2] {
        let at = place * self.scale + GUARD as f64;
        if !(1.0..(self.samples.len() as f64 - 2.0)).contains(&at) {
            return [0.0; 2];
        }
        let i = at as usize;
        let t = (at - i as f64) as f32;
        let Some([a, b, c, d]) = self.samples.get(i - 1..i + 3).and_then(|s| s.first_chunk())
        else {
            return [0.0; 2];
        };
        // Cubic curve through the two middle points.
        std::array::from_fn(|side| {
            let (a, b, c, d) = (a[side], b[side], c[side], d[side]);
            let slope = 0.5 * (c - a);
            let slope_end = 0.5 * (d - b);
            let (e, f) = (b - c, slope + slope_end);
            self.audible * (((2.0 * e + f) * t - 3.0 * e - f - slope) * t + slope).mul_add(t, b)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(cycles: f32, len: usize) -> Vec<[f32; 2]> {
        let at = |i: usize| (i as f32 * cycles * std::f32::consts::TAU).sin();
        (0..len).map(|i| [at(i), -at(i)]).collect()
    }

    #[test]
    fn it_reads_what_was_recorded_also_between_samples() {
        let sample = Sample::new(&tone(0.05, 10_000), 48_000.0);
        let level = sample.level(1.0);
        for i in 100..9_000 {
            let place = f64::from(i) * 1.013;
            let wanted = (place as f32 * 0.05 * std::f32::consts::TAU).sin();
            let [l, r] = level.read(place);
            assert!((l - wanted).abs() < 2.0e-3 && (l + r).abs() < 1.0e-6, "{place}");
        }
        for outside in [-1.0e12, -10.0, 1.0e6, f64::INFINITY, f64::NAN] {
            assert_eq!(level.read(outside), [0.0; 2]);
        }
    }

    #[test]
    fn faster_levels_leave_out_what_would_be_too_high() {
        let sample = Sample::new(&tone(0.4, 20_000), 48_000.0);
        let peak = |speed| {
            let level = sample.level(speed);
            (0..5_000).fold(0.0_f32, |p, i| p.max(level.read(f64::from(i) * 1.7 + 2_000.0)[0]))
        };
        assert!(peak(1.0) > 0.9);
        assert!(peak(2.5) > 0.9, "0.4 x 2.5 = 1 is removed later");
        assert!(peak(12.0) < 1.0e-3);
    }

    #[test]
    fn odd_recordings_are_harmless() {
        for sound in [vec![], vec![[f32::NAN, f32::INFINITY]; 3], vec![[1.0; 2]; 1]] {
            let sample = Sample::new(&sound, f32::NAN);
            assert!(sample.level(1.0e9).read(0.0)[0].is_finite());
            assert_eq!(sample.len(), sound.len());
        }
        let long = Sample::new(&vec![[0.0; 2]; 40_000], 1_000.0);
        assert_eq!(long.len(), 30_000);
    }
}
