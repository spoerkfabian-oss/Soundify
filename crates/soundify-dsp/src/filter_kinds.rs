//! Filters that are no simple stages: ladder, comb, vowel and phaser. They run at the double
//! sample rate, and like the stages they stay stable however fast their settings move.

use std::f32::consts::PI;

use realfft::num_complex::Complex32;

use crate::factory::VOWELS;
use crate::halfband::DOUBLE_BLOCK;

/// Lowest pitch of the comb in Hz.
const LOWEST_COMB: f32 = 20.0;
/// Below this a delay counts as silent.
const SILENCE: f32 = 1.0e-6;
/// Where the notches of the phaser are, against the cutoff.
const PHASER: [f32; 3] = [0.4, 1.0, 2.5];

/// How a filter works inside. A change is faded, everything else is ramped.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Family {
    /// Two state-variable stages, see `filter.rs`.
    #[default]
    Stages,
    /// Four poles with feedback around all of them, heard after the second one.
    Ladder12,
    /// The same, heard after the fourth.
    Ladder24,
    /// A short echo with feedback: rings at all harmonics of the cutoff.
    Comb,
    /// The same with turned feedback: only at the odd ones.
    OddComb,
    /// Three formants that move through A, E, I, O, U with the cutoff.
    Vowel,
    /// Turned phases against the plain sound: three moving notches.
    Phaser,
}

/// Everything the loops need, moved evenly during a block.
type Coefficients = [f32; 7];

impl Family {
    /// The settings for one moment.
    fn coefficients(self, hz: f32, resonance: f32, sample_rate: f32) -> Coefficients {
        let double = 2.0 * sample_rate;
        let warped = |hz: f32| (PI * (hz / double).clamp(1.0e-5, 0.24)).tan();
        let ratio = |from: f32, to: f32| from * (to / from).powf(resonance);
        match self {
            Self::Stages => [0.0; 7],
            Self::Ladder12 | Self::Ladder24 => {
                let most = if self == Self::Ladder24 { 3.8 } else { 3.5 };
                let feedback = most * resonance;
                // The feedback takes away bass; half of it comes back.
                let gain = 1.0 + 0.5 * feedback;
                [warped(hz), feedback, gain, 0.0, 0.0, 0.0, 0.0]
            }
            Self::Comb | Self::OddComb => {
                let (sign, part) = if self == Self::Comb {
                    (1.0, 1.0)
                } else {
                    (-1.0, 0.5)
                };
                let feedback = 0.4 + 0.57 * resonance;
                let delay = part * double / hz.max(LOWEST_COMB);
                let gain = (1.0 - feedback * feedback).sqrt();
                [delay.max(2.0), sign * feedback, gain, 0.0, 0.0, 0.0, 0.0]
            }
            Self::Vowel => {
                let place = (hz.max(20.0) / 20.0).log2() / 1_000.0_f32.log2();
                let place = place.clamp(0.0, 1.0) * (VOWELS.len() - 1) as f32;
                let i = (place as usize).min(VOWELS.len() - 2);
                let blend = place - i as f32;
                let formant = |f: usize| {
                    let ((hz_0, gain_0), (hz_1, gain_1)) = (VOWELS[i][f], VOWELS[i + 1][f]);
                    let hz = hz_0 * (hz_1 / hz_0).powf(blend);
                    (warped(hz), 1.5 * (gain_0 + (gain_1 - gain_0) * blend))
                };
                let [a, b, c] = [formant(0), formant(1), formant(2)];
                [a.0, b.0, c.0, a.1, b.1, c.1, 1.0 / ratio(3.0, 30.0)]
            }
            Self::Phaser => {
                let [a, b, c] = PHASER.map(|f| warped(f * hz));
                [a, b, c, 0.0, 0.0, 0.0, 1.0 / ratio(0.4, 6.0)]
            }
        }
    }

    /// How much louder a tone gets, as [`crate::filter_gain`].
    pub fn gain(self, cutoff: f32, resonance: f32, hz: f32, sample_rate: f32) -> f32 {
        let c = self.coefficients(cutoff, resonance, sample_rate);
        let one = Complex32::new(1.0, 0.0);
        let tone = (PI * hz / (2.0 * sample_rate)).tan();
        let band = |g: f32| {
            let w = tone / g;
            let top = Complex32::new(0.0, c[6] * w);
            top / (top + 1.0 - w * w)
        };
        match self {
            Self::Stages => 1.0,
            Self::Ladder12 | Self::Ladder24 => {
                let pole = one / Complex32::new(1.0, tone / c[0]);
                let two = pole * pole;
                let heard = if self == Self::Ladder24 {
                    two * two
                } else {
                    two
                };
                (heard * c[2] / (two * two * c[1] + 1.0)).norm()
            }
            Self::Comb | Self::OddComb => {
                let whole = c[0].floor();
                let part = c[0] - whole;
                let turn = PI * hz / sample_rate;
                let near = Complex32::from_polar(1.0 - part, -turn * whole);
                let far = Complex32::from_polar(part, -turn * (whole + 1.0));
                (one * c[2] / (one - (near + far) * c[1])).norm()
            }
            Self::Vowel => (0..3)
                .map(|i| band(c[i]) * c[3 + i])
                .sum::<Complex32>()
                .norm(),
            Self::Phaser => {
                let turned = (0..3).fold(one, |all, i| all * (one - band(c[i]) * 2.0));
                ((turned + 1.0) * 0.5).norm()
            }
        }
    }
}

/// What such a filter remembers. Creating the delay allocates, everything else is real-time
/// safe.
#[derive(Debug, Clone, Default)]
pub struct Cells {
    /// Two integrators per cell and side.
    states: [[[f32; 2]; 2]; 3],
    /// Left and right one after the other; the length of each is a power of two.
    delay: Vec<f32>,
    write: usize,
    /// Samples since something louder than silence went into the delay.
    quiet: usize,
}

impl Cells {
    /// Silent, with room for the lowest comb.
    pub fn new(sample_rate: f32) -> Self {
        let longest = (2.0 * sample_rate / LOWEST_COMB) as usize + 4;
        let len = longest.clamp(8, 1 << 20).next_power_of_two();
        Self {
            delay: vec![0.0; 2 * len],
            quiet: len,
            ..Self::default()
        }
    }

    /// Forgets all sound.
    pub fn clear(&mut self) {
        self.states = Default::default();
        let len = self.delay.len() / 2;
        // Only a comb writes here.
        if self.quiet < len {
            self.delay.fill(0.0);
            self.quiet = len;
        }
    }

    /// True if something still sounds inside.
    pub fn rings(&self) -> bool {
        self.quiet < self.delay.len() / 2
            || (self.states.iter().flatten().flatten()).any(|s| s.abs() > SILENCE)
    }

    /// Filters `len` samples in place. Cutoff and resonance are those at the start and the
    /// end.
    pub fn run(
        &mut self,
        family: Family,
        hz: [f32; 2],
        resonance: [f32; 2],
        sample_rate: f32,
        sound: &mut [[f32; DOUBLE_BLOCK]; 2],
        len: usize,
    ) {
        let [start, end] = [0, 1].map(|i| family.coefficients(hz[i], resonance[i], sample_rate));
        let per_sample = 1.0 / len.max(1) as f32;
        let steps: Coefficients = std::array::from_fn(|i| (end[i] - start[i]) * per_sample);
        match family {
            Family::Stages => {}
            Family::Ladder12 | Family::Ladder24 => {
                let after = if family == Family::Ladder24 { 3 } else { 1 };
                self.each(start, steps, sound, len, |cells, side, c, x| {
                    let ([first, second, _], [g, feedback, gain, ..]) = (cells, c);
                    let [a, b] = &mut first[side];
                    let [c, d] = &mut second[side];
                    let part = 1.0 / (1.0 + g);
                    let all = g * part;
                    // What the last pole will give, without a delay in the feedback.
                    let rest = (((*a * all + *b) * all + *c) * all + *d) * part;
                    let mut x = x * gain;
                    x = (x - feedback * rest) / (1.0 + feedback * all * all * all * all);
                    let mut heard = 0.0;
                    for (i, state) in [a, b, c, d].into_iter().enumerate() {
                        x = (g * x + *state) * part;
                        *state = 2.0 * x - *state;
                        if i == after {
                            heard = x;
                        }
                    }
                    heard
                });
            }
            Family::Vowel => self.each(start, steps, sound, len, |cells, side, c, x| {
                let mut sum = 0.0;
                for (i, cell) in cells.iter_mut().enumerate() {
                    sum += c[3 + i] * band(&mut cell[side], c[i], c[6], x);
                }
                sum
            }),
            Family::Phaser => self.each(start, steps, sound, len, |cells, side, c, x| {
                let mut turned = x;
                for (cell, g) in cells.iter_mut().zip(c) {
                    turned -= 2.0 * band(&mut cell[side], g, c[6], turned);
                }
                0.5 * (x + turned)
            }),
            Family::Comb | Family::OddComb => self.comb(start, steps, sound, len),
        }
        // Tiny numbers would be slow to compute with.
        for state in self.states.iter_mut().flatten().flatten() {
            if state.abs() < 1.0e-15 {
                *state = 0.0;
            }
        }
    }

    #[inline]
    fn each(
        &mut self,
        mut c: Coefficients,
        steps: Coefficients,
        sound: &mut [[f32; DOUBLE_BLOCK]; 2],
        len: usize,
        next: impl Fn(&mut [[[f32; 2]; 2]; 3], usize, Coefficients, f32) -> f32,
    ) {
        let [left, right] = sound;
        for (l, r) in left.iter_mut().zip(right).take(len) {
            *l = next(&mut self.states, 0, c, *l);
            *r = next(&mut self.states, 1, c, *r);
            c.iter_mut().zip(&steps).for_each(|(c, step)| *c += step);
        }
    }

    fn comb(
        &mut self,
        [mut delay, mut feedback, mut gain, ..]: Coefficients,
        steps: Coefficients,
        sound: &mut [[f32; DOUBLE_BLOCK]; 2],
        len: usize,
    ) {
        let size = self.delay.len() / 2;
        if size < 8 {
            return;
        }
        let mask = size - 1;
        let (past_left, past_right) = self.delay.split_at_mut(size);
        let [left, right] = sound;
        for (l, r) in left.iter_mut().zip(right).take(len) {
            let at = delay.clamp(1.0, (size - 2) as f32);
            let whole = at as usize;
            let part = at - whole as f32;
            let near = self.write.wrapping_sub(whole) & mask;
            let far = near.wrapping_sub(1) & mask;
            let mut loud = false;
            for (x, past) in [(l, &mut *past_left), (r, &mut *past_right)] {
                let echo = past[near] + (past[far] - past[near]) * part;
                let mut y = *x * gain + feedback * echo;
                if y.abs() < SILENCE {
                    y = 0.0;
                } else {
                    loud = true;
                }
                past[self.write & mask] = y;
                *x = y;
            }
            self.quiet = if loud { 0 } else { (self.quiet + 1).min(size) };
            self.write = (self.write + 1) & mask;
            delay += steps[0];
            feedback += steps[1];
            gain += steps[2];
        }
    }
}

/// One sample of a bandpass with a peak of 1. `k` is its damping.
#[inline]
fn band([s1, s2]: &mut [f32; 2], g: f32, k: f32, x: f32) -> f32 {
    let a1 = 1.0 / (1.0 + g * (g + k));
    let rest = x - *s2;
    let band = a1 * (*s1 + g * rest);
    let low = *s2 + g * band;
    *s1 = 2.0 * band - *s1;
    *s2 = 2.0 * low - *s2;
    k * band
}
