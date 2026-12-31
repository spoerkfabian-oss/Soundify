//! Recordings, prepared for playing at any pitch without aliasing.

use realfft::num_complex::Complex32;
use realfft::RealFftPlanner;

use crate::partials::Partials;

/// Longest recording in seconds; the rest is cut.
pub const MAX_SAMPLE_SECONDS: f32 = 30.0;
/// Silence around every level, so that reading at the edges needs no decisions.
const GUARD: usize = 8;
/// Shortest level.
const MIN_LEN: usize = 64;

/// Samples that go on beyond the ends of a recording made for loops.
const AROUND: usize = 100;

/// Is the step from the last sample to the first no larger than those around it?
fn is_seamless(sound: &[[f32; 2]]) -> bool {
    if sound.len() < 2 * AROUND {
        return false;
    }
    let (start, end) = (&sound[..AROUND], &sound[sound.len() - AROUND..]);
    let step = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
    let around = [start, end]
        .iter()
        .flat_map(|part| part.windows(2))
        .fold(0.0, |p: f32, w| p.max(step(w[0], w[1])));
    step(end[AROUND - 1], start[0]) <= 1.2 * around
}

/// A stereo recording. Like a wavetable it is stored several times: every level has half the
/// harmonics of the one before, and twice as many samples as it needs, so that reading between
/// them stays clean.
#[derive(Debug, Clone)]
pub struct Sample {
    /// Length of the recording in its own samples.
    len: usize,
    rate: f32,
    /// The end leads back to the start, as in recordings made for loops.
    seamless: bool,
    levels: Vec<Vec<[f32; 2]>>,
    partials: Partials,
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
        let seamless = is_seamless(&sound[..len]);
        let sound = &sound[..len];
        // Both take a while.
        let (levels, partials) = std::thread::scope(|threads| {
            let partials = threads.spawn(|| Partials::new(sound, rate));
            (levels(sound, padded, seamless), partials.join())
        });
        Self {
            len,
            rate,
            seamless,
            levels,
            partials: partials.unwrap_or_default(),
        }
    }

    /// Length in samples of the recording.
    pub fn len(&self) -> usize {
        self.len
    }

    /// True without any sound.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether it can start over at its end without a blend.
    pub(crate) fn is_seamless(&self) -> bool {
        self.seamless
    }

    /// The tones it consists of.
    pub(crate) fn partials(&self) -> &Partials {
        &self.partials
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

/// The versions with ever fewer harmonics; `padded` is the length to transform.
fn levels(sound: &[[f32; 2]], padded: usize, seamless: bool) -> Vec<Vec<[f32; 2]>> {
    let len = sound.len();
    let mut planner = RealFftPlanner::<f32>::new();
    let forward = planner.plan_fft_forward(padded);
    let spectra = [0, 1].map(|side| {
        let mut input = vec![0.0; padded];
        let clean = |s: f32| if s.is_finite() { s } else { 0.0 };
        for (to, from) in input.iter_mut().zip(&sound[..len]) {
            *to = clean(from[side]);
        }
        if seamless {
            // The sound goes on beyond both ends, so that nothing rings at the seam.
            for i in 0..AROUND {
                input[len + i] = clean(sound[i][side]);
                input[padded - 1 - i] = clean(sound[len - 1 - i][side]);
            }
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
            if seamless {
                for i in 0..GUARD {
                    level[i][side] = level[level_len + i][side];
                }
            }
        }
        levels.push(level);
        level_len /= 2;
    }
    levels
}

/// Weights of the six samples around a place, as polynomials of the way between the two in
/// the middle: one row per power, with two zeros because eight are computed at once.
/// Calculated for the smallest error with tones up to a quarter of the rate, which is all a
/// level holds: 58 dB below a tone in the middle of that range, more below lower ones.
const CURVE: [[f32; 8]; 4] = [
    [
        -0.000694, 0.001939, 0.998414, -0.000509, 0.001377, -0.000570, 0.0, 0.0,
    ],
    [
        0.103356, -0.641460, -0.209171, 1.00974, -0.329351, 0.071740, 0.0, 0.0,
    ],
    [
        -0.134598, 0.951883, -1.568688, 0.768119, 0.018929, -0.040497, 0.0, 0.0,
    ],
    [
        0.031367, -0.310985, 0.778935, -0.778935, 0.310985, -0.031367, 0.0, 0.0,
    ],
];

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
        // Far too large, too small or "not a number" is no place in the sound.
        let i = at as i32;
        let near = usize::try_from(i.max(0) - 2)
            .ok()
            .and_then(|first| self.samples.get(first..))
            .and_then(|near| near.first_chunk::<8>());
        near.map_or([0.0; 2], |near| {
            self.blend(near, (at - f64::from(i)) as f32)
        })
    }

    /// Reads one place after the other, `step` apart. Faster than [`Self::read`].
    pub fn run(&self, place: f64, step: f64) -> Run<'_> {
        const ONE: f64 = 4_294_967_296.0;
        // The first of the samples around a place lies two before it. What does not fit the
        // numbers is cut to their range, where no sound is.
        let first = place * self.scale + GUARD as f64 - 2.0;
        Run {
            view: *self,
            at: (first * ONE) as i64,
            step: (step * self.scale * ONE) as i64,
        }
    }

    /// The sound `t` of the way between the two samples in the middle.
    #[inline(always)]
    fn blend(&self, near: &[[f32; 2]; 8], t: f32) -> [f32; 2] {
        let mut weights = CURVE[3];
        for row in CURVE[..3].iter().rev() {
            for (w, c) in weights.iter_mut().zip(row) {
                *w = *w * t + c;
            }
        }
        // Two pairs of sides at a time.
        let mut sums = [[0.0_f32; 2]; 2];
        for (pair, w) in near.chunks_exact(2).zip(weights.chunks_exact(2)) {
            for ((sum, sound), w) in sums.iter_mut().zip(pair).zip(w) {
                sum[0] += sound[0] * w;
                sum[1] += sound[1] * w;
            }
        }
        let out = [0, 1].map(|side| sums[0][side] + sums[1][side]);
        out.map(|s| s * self.audible)
    }
}

/// Moves evenly through a level.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Run<'a> {
    view: LevelView<'a>,
    /// The first of the samples around the place; the lower 32 bits are the part after the
    /// point.
    at: i64,
    step: i64,
}

impl Run<'_> {
    /// The sound at the place, and goes on to the next one.
    #[inline(always)]
    pub fn next(&mut self) -> [f32; 2] {
        let at = self.at;
        self.at = at.wrapping_add(self.step);
        // Places before the sound become far too large ones.
        let near = usize::try_from(at >> 32)
            .ok()
            .and_then(|first| self.view.samples.get(first..))
            .and_then(|near| near.first_chunk::<8>());
        // Signed numbers convert faster.
        let t = ((at as u32) >> 1) as i32 as f32 * (1.0 / 2_147_483_648.0);
        near.map_or([0.0; 2], |near| self.view.blend(near, t))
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
            assert!(
                (l - wanted).abs() < 2.0e-3 && (l + r).abs() < 1.0e-6,
                "{place}"
            );
        }
        let (mut run, mut place) = (level.run(100.0, 1.013), 100.0);
        for _ in 0..8_000 {
            let ([l, r], [wanted, _]) = (run.next(), level.read(place));
            assert!((l - wanted).abs() < 1.0e-4 && (l + r).abs() < 1.0e-6);
            place += 1.013;
        }
        for outside in [-1.0e12, -10.0, 1.0e6, f64::INFINITY, f64::NAN] {
            let sound = level.run(outside, 0.0).next();
            assert!(outside.is_nan() || sound == [0.0; 2], "{outside}");
            assert!(level.run(outside, outside).next()[0].is_finite());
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
            (0..5_000).fold(0.0_f32, |p, i| {
                p.max(level.read(f64::from(i) * 1.7 + 2_000.0)[0])
            })
        };
        assert!(peak(1.0) > 0.9);
        assert!(peak(2.5) > 0.9, "0.4 x 2.5 = 1 is removed later");
        assert!(peak(12.0) < 1.0e-3);
    }

    #[test]
    fn odd_recordings_are_harmless() {
        for sound in [
            vec![],
            vec![[f32::NAN, f32::INFINITY]; 3],
            vec![[1.0; 2]; 1],
        ] {
            let sample = Sample::new(&sound, f32::NAN);
            assert!(sample.level(1.0e9).read(0.0)[0].is_finite());
            assert_eq!(sample.len(), sound.len());
        }
        let long = Sample::new(&vec![[0.0; 2]; 40_000], 1_000.0);
        assert_eq!(long.len(), 30_000);
    }
}
