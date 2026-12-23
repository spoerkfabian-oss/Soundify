//! Doubles the sample rate for oversampling and halves it again.

use crate::oscillator::StereoBlock;
use crate::CONTROL_BLOCK;

/// Filter coefficients on one side of the centre that are not zero.
const PAIRS: usize = 16;
/// Input samples the filter looks back.
const HISTORY: usize = 4 * PAIRS - 2;
/// Samples at the double rate in one control block.
pub const DOUBLE_BLOCK: usize = 2 * CONTROL_BLOCK;
/// Output samples until the filter has forgotten its input.
const RINGING: usize = HISTORY / 2 + 1;

/// Lowpass at a quarter of its sample rate: flat up to 20 kHz and at least 75 dB down from
/// 28 kHz on, for 96 kHz.
#[derive(Debug, Clone, Copy)]
pub struct Halfband {
    /// Coefficients at distance 1, 3, 5, ... from the centre.
    side: [f32; PAIRS],
}

impl Halfband {
    /// Computes the coefficients (a sinc with a Kaiser window).
    pub fn new() -> Self {
        const BETA: f64 = 7.5;
        // Modified Bessel function of order zero.
        let bessel = |x: f64| {
            let (mut sum, mut term) = (1.0, 1.0);
            for k in 1..40 {
                term *= (x / (2.0 * f64::from(k))).powi(2);
                sum += term;
            }
            sum
        };
        let mut side = [0.0; PAIRS];
        for (i, c) in side.iter_mut().enumerate() {
            let distance = (2 * i + 1) as f64;
            let sinc =
                (std::f64::consts::FRAC_PI_2 * distance).sin() / (std::f64::consts::PI * distance);
            let edge = distance / (2 * PAIRS) as f64;
            *c = (sinc * bessel(BETA * (1.0 - edge * edge).sqrt()) / bessel(BETA)) as f32;
        }
        // Exactly 1 at frequency zero; the centre is 0.5.
        let sum: f32 = side.iter().sum();
        Self {
            side: side.map(|c| c * 0.25 / sum),
        }
    }
}

/// Samples before the newest one that doubling the rate looks at.
const BEFORE: usize = 2 * PAIRS - 1;

/// Doubles the sample rate of one stereo signal.
#[derive(Debug, Clone, Copy)]
pub struct Interpolator {
    history: [[f32; BEFORE]; 2],
}

impl Default for Interpolator {
    fn default() -> Self {
        Self {
            history: [[0.0; BEFORE]; 2],
        }
    }
}

impl Interpolator {
    /// Turns `len` samples (at most a control block) into `2 * len`.
    pub fn run(
        &mut self,
        filter: &Halfband,
        input: &StereoBlock,
        len: usize,
        out: &mut [[f32; DOUBLE_BLOCK]; 2],
    ) {
        let len = len.min(CONTROL_BLOCK);
        for ((history, input), out) in self.history.iter_mut().zip(input).zip(out) {
            let mut line = [0.0; BEFORE + CONTROL_BLOCK];
            let (old, new) = line.split_at_mut(BEFORE);
            old.copy_from_slice(history);
            new.copy_from_slice(input);
            let windows = line.windows(BEFORE + 1).take(len);
            for (out, x) in out.chunks_exact_mut(2).zip(windows) {
                let (before, after) = x.split_at(PAIRS);
                let pairs = before.iter().rev().zip(after);
                let between: f32 = pairs.zip(&filter.side).map(|((a, b), c)| (a + b) * c).sum();
                if let ([first, second], Some(sample)) = (out, before.last()) {
                    *first = *sample;
                    *second = 2.0 * between;
                }
            }
            history.copy_from_slice(&line[len..len + BEFORE]);
        }
    }

    /// Whether a sample it still remembers fulfils `test`.
    pub fn contains(&self, test: impl Fn(&f32) -> bool) -> bool {
        self.history.iter().flatten().any(test)
    }
}

/// The filter state of one stereo signal.
#[derive(Debug, Clone, Copy)]
pub struct Decimator {
    history: [[f32; HISTORY]; 2],
    /// Output samples that still contain earlier input.
    ringing: usize,
}

impl Default for Decimator {
    fn default() -> Self {
        Self {
            history: [[0.0; HISTORY]; 2],
            ringing: 0,
        }
    }
}

impl Decimator {
    /// Filters `2 * len` samples and adds `len` samples (at most a control block) to `out`.
    pub fn add(
        &mut self,
        filter: &Halfband,
        input: &[[f32; DOUBLE_BLOCK]; 2],
        len: usize,
        out: &mut StereoBlock,
    ) {
        self.ringing = RINGING;
        self.run(filter, input, len, out);
    }

    /// Call instead of [`Decimator::add`] when there is no input: adds what is left of the
    /// earlier one.
    pub fn finish(&mut self, filter: &Halfband, len: usize, out: &mut StereoBlock) {
        if self.ringing > 0 {
            self.ringing = self.ringing.saturating_sub(len);
            self.run(filter, &[[0.0; DOUBLE_BLOCK]; 2], len, out);
        }
    }

    fn run(
        &mut self,
        filter: &Halfband,
        input: &[[f32; DOUBLE_BLOCK]; 2],
        len: usize,
        out: &mut StereoBlock,
    ) {
        let len = len.min(CONTROL_BLOCK);
        for ((history, input), out) in self.history.iter_mut().zip(input).zip(out) {
            let mut line = [0.0; HISTORY + DOUBLE_BLOCK];
            let (old, new) = line.split_at_mut(HISTORY);
            old.copy_from_slice(history);
            new.copy_from_slice(input);
            for (o, x) in out
                .iter_mut()
                .zip(line.windows(HISTORY + 1).step_by(2))
                .take(len)
            {
                let (before, rest) = x.split_at(HISTORY / 2);
                let Some((centre, after)) = rest.split_first() else {
                    continue;
                };
                let pairs = before.iter().rev().step_by(2).zip(after.iter().step_by(2));
                let sides: f32 = pairs.zip(&filter.side).map(|((a, b), c)| (a + b) * c).sum();
                *o += centre * 0.5 + sides;
            }
            history.copy_from_slice(&line[2 * len..2 * len + HISTORY]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gain for a sine; `frequency` in cycles per sample of the double rate.
    fn gain(frequency: f64) -> f32 {
        let (filter, mut state) = (Halfband::new(), Decimator::default());
        let (mut peak, mut n) = (0.0_f32, 0.0);
        for block in 0..100 {
            let mut input = [[0.0; DOUBLE_BLOCK]; 2];
            for s in &mut input[0] {
                *s = (std::f64::consts::TAU * frequency * n).sin() as f32;
                n += 1.0;
            }
            let mut out = [[0.0; CONTROL_BLOCK]; 2];
            state.add(&filter, &input, CONTROL_BLOCK, &mut out);
            assert_eq!(out[1], [0.0; CONTROL_BLOCK]);
            if block > 2 {
                peak = out[0].iter().fold(peak, |p, s| p.max(s.abs()));
            }
        }
        peak
    }

    #[test]
    fn audible_sound_passes_and_what_would_alias_does_not() {
        for hz in [100.0, 10_000.0, 19_500.0] {
            let g = gain(hz / 96_000.0);
            assert!((g - 1.0).abs() < 0.03, "{hz} Hz: {g}");
        }
        for hz in [28_500.0, 35_000.0, 47_000.0] {
            let g = gain(hz / 96_000.0);
            assert!(g < 2.0e-4, "{hz} Hz: {g}");
        }
    }

    #[test]
    fn doubling_and_halving_the_rate_only_delays_the_sound() {
        let filter = Halfband::new();
        let (mut up, mut down) = (Interpolator::default(), Decimator::default());
        let tone = |n: f32| (n * 0.9).sin();
        let mut heard = Vec::new();
        for (block, len) in [32, 7, 32, 1, 20, 32, 32, 32].into_iter().enumerate() {
            let start = heard.len();
            let mut input = [[0.0; CONTROL_BLOCK]; 2];
            for (i, s) in input[1].iter_mut().enumerate().take(len) {
                *s = tone((start + i) as f32);
            }
            let mut double = [[0.0; DOUBLE_BLOCK]; 2];
            up.run(&filter, &input, len, &mut double);
            let mut out = [[0.0; CONTROL_BLOCK]; 2];
            down.add(&filter, &double, len, &mut out);
            assert_eq!(out[0], [0.0; CONTROL_BLOCK], "block {block}");
            heard.extend_from_slice(&out[1][..len]);
        }
        for (i, s) in heard.iter().enumerate().skip(80) {
            let wanted = tone(i as f32 - 31.5);
            assert!((s - wanted).abs() < 2.0e-3, "sample {i}: {s}, not {wanted}");
        }
    }

    #[test]
    fn the_sound_rings_out_completely_in_blocks_of_any_length() {
        let filter = Halfband::new();
        let impulse = |finish: usize| {
            let mut state = Decimator::default();
            let mut input = [[0.0; DOUBLE_BLOCK]; 2];
            input[0][1] = 1.0;
            let mut out = [[0.0; CONTROL_BLOCK]; 2];
            state.add(&filter, &input, 1, &mut out);
            let mut sum = out[0][0];
            for _ in 0..100 {
                let mut out = [[0.0; CONTROL_BLOCK]; 2];
                state.finish(&filter, finish, &mut out);
                sum += out[0].iter().sum::<f32>();
            }
            assert_eq!(state.ringing, 0);
            sum
        };
        // Odd or even input samples carry half of the gain each.
        for finish in [1, 7, 32] {
            assert!((impulse(finish) - 0.5).abs() < 1.0e-4, "{finish}");
        }
    }
}
