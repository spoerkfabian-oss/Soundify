//! Doubles the sample rate for oversampling and halves it again, almost without delay.
//!
//! Both use a recursive halfband lowpass made of two chains of allpasses, one for every other
//! sample. It delays low tones by about one sample. A filter that treats all tones alike
//! would need 16, and sound that comes late no longer fits to its envelope and to the
//! sources beside it.

use std::f64::consts::PI;

use crate::oscillator::StereoBlock;
use crate::CONTROL_BLOCK;

/// Allpasses per chain.
const CHAIN: usize = 4;
/// Half the width of the slope, as a share of the double sample rate: flat up to 20 kHz
/// for 44.1 kHz.
const TRANSITION: f64 = 0.023;
/// Samples at the double rate in one control block.
pub const DOUBLE_BLOCK: usize = 2 * CONTROL_BLOCK;
/// Smaller numbers count as silence.
const SILENCE: f32 = 1.0e-7;

/// Left and right of the first chain, then of the second. Computed side by side, which
/// processors do in one go.
type Lanes = [f32; 4];

/// The coefficients: flat up to 0.227 and at least 75 dB down from 0.273 of the double
/// sample rate.
#[derive(Debug, Clone, Copy)]
pub struct Halfband {
    /// Per place in the chains.
    places: [Lanes; CHAIN],
}

impl Halfband {
    /// Computes the coefficients of an elliptic halfband filter (Valenzuela and
    /// Constantinides, 1983).
    pub fn new() -> Self {
        let k = ((1.0 - 2.0 * TRANSITION) * PI / 4.0).tan().powi(2);
        let root = (1.0 - k * k).powf(0.25);
        let e = 0.5 * (1.0 - root) / (1.0 + root);
        let e4 = e.powi(4);
        let q = e * (1.0 + e4 * (2.0 + e4 * (15.0 + 150.0 * e4)));
        let order = (4 * CHAIN + 1) as f64;
        let coefficient = |number: usize| {
            let angle = (number + 1) as f64 * PI / order;
            let (mut top, mut bottom) = (0.0, 0.5);
            for i in 0..12 {
                let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
                let n = f64::from(i);
                top += sign * q.powf(n * (n + 1.0)) * ((2.0 * n + 1.0) * angle).sin();
                let n = n + 1.0;
                bottom -= sign * q.powf(n * n) * (2.0 * n * angle).cos();
            }
            let w = (top * q.powf(0.25) / bottom).powi(2);
            let x = ((1.0 - w * k) * (1.0 - w / k)).sqrt() / (1.0 + w);
            ((1.0 - x) / (1.0 + x)) as f32
        };
        Self {
            places: std::array::from_fn(|i| {
                let [first, second] = [2 * i, 2 * i + 1].map(coefficient);
                [first, first, second, second]
            }),
        }
    }
}

/// What the allpasses of both chains remember.
#[derive(Debug, Clone, Copy, Default)]
struct Chains {
    /// The last samples per place. The first place is the input.
    last: [Lanes; CHAIN + 1],
}

impl Chains {
    /// Sends one sample through every lane.
    #[inline(always)]
    fn run(&mut self, filter: &Halfband, mut x: Lanes) -> Lanes {
        let mut before = std::mem::replace(&mut self.last[0], x);
        for (place, c) in self.last[1..].iter_mut().zip(&filter.places) {
            let after = *place;
            for lane in 0..4 {
                x[lane] = (x[lane] - after[lane]) * c[lane] + before[lane];
            }
            before = after;
            *place = x;
        }
        x
    }

    /// Tiny numbers would be slow to compute with. Returns whether anything is left.
    fn tidy(&mut self) -> bool {
        let mut any = false;
        for x in self.last.iter_mut().flatten() {
            if x.abs() < SILENCE {
                *x = 0.0;
            } else {
                any = true;
            }
        }
        any
    }
}

/// Doubles the sample rate of one stereo signal.
#[derive(Debug, Clone, Copy, Default)]
pub struct Interpolator {
    chains: Chains,
    rings: bool,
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
        let ([left, right], [out_left, out_right]) = (input, out);
        let input = left.iter().zip(right);
        let out = out_left
            .chunks_exact_mut(2)
            .zip(out_right.chunks_exact_mut(2));
        for ((l, r), (out_l, out_r)) in input.zip(out).take(len) {
            let [l1, r1, l2, r2] = self.chains.run(filter, [*l, *r, *l, *r]);
            out_l.copy_from_slice(&[l1, l2]);
            out_r.copy_from_slice(&[r1, r2]);
        }
        self.rings = self.chains.tidy();
    }

    /// Whether earlier input still sounds.
    pub fn rings(&self) -> bool {
        self.rings
    }
}

/// Halves the sample rate of one stereo signal.
#[derive(Debug, Clone, Copy, Default)]
pub struct Decimator {
    chains: Chains,
    rings: bool,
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
        let ([left, right], [out_left, out_right]) = (input, out);
        let input = left.chunks_exact(2).zip(right.chunks_exact(2));
        for ((l, r), (out_l, out_r)) in input.zip(out_left.iter_mut().zip(out_right)).take(len) {
            let [l1, r1, l2, r2] = self.chains.run(filter, [l[1], r[1], l[0], r[0]]);
            *out_l += 0.5 * (l1 + l2);
            *out_r += 0.5 * (r1 + r2);
        }
        self.rings = self.chains.tidy();
    }

    /// Call instead of [`Decimator::add`] when there is no input: adds what is left of the
    /// earlier one.
    pub fn finish(&mut self, filter: &Halfband, len: usize, out: &mut StereoBlock) {
        if self.rings {
            self.add(filter, &[[0.0; DOUBLE_BLOCK]; 2], len, out);
        }
    }

    /// Whether earlier input still sounds.
    pub fn rings(&self) -> bool {
        self.rings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gain for a sine; `frequency` in cycles per sample of the double rate.
    fn gain(frequency: f64) -> f32 {
        let (filter, mut state) = (Halfband::new(), Decimator::default());
        let (mut peak, mut n) = (0.0_f32, 0.0);
        for block in 0..400 {
            let mut input = [[0.0; DOUBLE_BLOCK]; 2];
            for s in &mut input[0] {
                *s = (std::f64::consts::TAU * frequency * n).sin() as f32;
                n += 1.0;
            }
            let mut out = [[0.0; CONTROL_BLOCK]; 2];
            state.add(&filter, &input, CONTROL_BLOCK, &mut out);
            assert_eq!(out[1], [0.0; CONTROL_BLOCK]);
            if block > 200 {
                peak = out[0].iter().fold(peak, |p, s| p.max(s.abs()));
            }
        }
        peak
    }

    #[test]
    fn audible_sound_passes_and_what_would_alias_does_not() {
        for hz in [100.0, 10_000.0, 21_500.0] {
            let g = gain(hz / 96_000.0);
            assert!((g - 1.0).abs() < 0.03, "{hz} Hz: {g}");
        }
        for hz in [26_500.0, 35_000.0, 47_000.0] {
            let g = gain(hz / 96_000.0);
            assert!(g < 2.0e-4, "{hz} Hz: {g}");
        }
    }

    #[test]
    fn doubling_and_halving_the_rate_keeps_the_sound_almost_without_delay() {
        let filter = Halfband::new();
        for (step, delay) in [(0.05_f32, 3.0), (0.9, 3.5)] {
            let (mut up, mut down) = (Interpolator::default(), Decimator::default());
            let mut heard = Vec::new();
            for len in [32, 7, 32, 1, 20, 32, 32, 32].repeat(150) {
                let start = heard.len();
                let mut input = [[0.0; CONTROL_BLOCK]; 2];
                for (i, s) in input[1].iter_mut().enumerate().take(len) {
                    *s = ((start + i) as f32 * step).sin();
                }
                let mut double = [[0.0; DOUBLE_BLOCK]; 2];
                up.run(&filter, &input, len, &mut double);
                let mut out = [[0.0; CONTROL_BLOCK]; 2];
                down.add(&filter, &double, len, &mut out);
                assert_eq!(out[0], [0.0; CONTROL_BLOCK]);
                heard.extend_from_slice(&out[1][..len]);
            }
            // Amplitude and phase of the tone.
            let (mut a, mut b) = (0.0, 0.0);
            let count = heard.len() - 1_000;
            for (i, s) in heard.iter().enumerate().skip(1_000) {
                let (sin, cos) = (i as f64 * f64::from(step)).sin_cos();
                a += f64::from(*s) * sin * 2.0 / count as f64;
                b -= f64::from(*s) * cos * 2.0 / count as f64;
            }
            assert!((a.hypot(b) - 1.0).abs() < 0.01, "{}", a.hypot(b));
            let late = b.atan2(a) / f64::from(step);
            assert!(late > 0.0 && late < delay, "{late} samples");
        }
    }

    #[test]
    fn the_sound_rings_out_completely_in_blocks_of_any_length() {
        let filter = Halfband::new();
        for finish in [1, 7, 32] {
            let mut state = Decimator::default();
            let mut input = [[0.0; DOUBLE_BLOCK]; 2];
            input[0][1] = 1.0;
            let mut out = [[0.0; CONTROL_BLOCK]; 2];
            state.add(&filter, &input, 1, &mut out);
            let mut sum = out[0][0];
            for _ in 0..3_000 {
                let mut out = [[0.0; CONTROL_BLOCK]; 2];
                state.finish(&filter, finish, &mut out);
                sum += out[0].iter().sum::<f32>();
            }
            assert!(!state.rings());
            // Odd or even input samples carry half of the gain each.
            assert!((sum - 0.5).abs() < 1.0e-4, "{finish}: {sum}");
        }
    }
}
