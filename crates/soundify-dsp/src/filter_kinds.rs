//! Filters that are no simple stages: ladder, comb, vowel, phaser and ring modulator. They run at the double
//! sample rate, and like the stages they stay stable however fast their settings move.

use std::f32::consts::{PI, SQRT_2, TAU};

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
    /// A ladder whose feedback is distorted, heard after the second pole.
    Dirty12,
    /// The same, heard after the fourth.
    Dirty24,
    /// Three formants that move with the cutoff; morph goes through A, E, I, O, U.
    Formant,
    /// Multiplies the sound with a tone of the cutoff frequency.
    RingMod,
}

/// Where the knobs are at one moment.
#[derive(Debug, Clone, Copy)]
pub struct Setting {
    /// Cutoff in Hz.
    pub hz: f32,
    /// 0 to 1.
    pub resonance: f32,
    /// 0 to 1.
    pub morph: f32,
}

/// Three formants on the way through the vowels (0 to 1): frequency and loudness.
fn formants(way: f32) -> [(f32, f32); 3] {
    let place = way.clamp(0.0, 1.0) * (VOWELS.len() - 1) as f32;
    let i = (place as usize).min(VOWELS.len() - 2);
    let blend = place - i as f32;
    std::array::from_fn(|f| {
        let ((hz_0, gain_0), (hz_1, gain_1)) = (VOWELS[i][f], VOWELS[i + 1][f]);
        let hz = hz_0 * (hz_1 / hz_0).powf(blend);
        (hz, 1.5 * (gain_0 + (gain_1 - gain_0) * blend))
    })
}

/// Everything the loops need, moved evenly during a block.
type Coefficients = [f32; 7];

impl Family {
    /// The settings for one moment.
    fn coefficients(self, set: Setting, sample_rate: f32) -> Coefficients {
        let Setting {
            hz,
            resonance,
            morph,
        } = set;
        let double = 2.0 * sample_rate;
        let warped = |hz: f32| (PI * (hz / double).clamp(1.0e-5, 0.24)).tan();
        let ratio = |from: f32, to: f32| from * (to / from).powf(resonance);
        match self {
            Self::Stages => [0.0; 7],
            Self::Ladder12 | Self::Ladder24 | Self::Dirty12 | Self::Dirty24 => {
                let most = if matches!(self, Self::Ladder24 | Self::Dirty24) {
                    3.8
                } else {
                    3.5
                };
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
                let way = (hz.max(20.0) / 20.0).log2() / 1_000.0_f32.log2();
                let [a, b, c] = formants(way).map(|(hz, gain)| (warped(hz), gain));
                [a.0, b.0, c.0, a.1, b.1, c.1, 1.0 / ratio(3.0, 30.0)]
            }
            Self::Formant => {
                // At 1 kHz the voice is natural, above it a small one, below it a giant.
                let size = hz / 1_000.0;
                let [a, b, c] = formants(morph).map(|(hz, gain)| (warped(hz * size), gain));
                [a.0, b.0, c.0, a.1, b.1, c.1, 1.0 / ratio(3.0, 30.0)]
            }
            Self::RingMod => {
                // Resonance adds a third harmonic, as long as nothing folds back.
                let room = (2.0 - 24.0 * hz / double).clamp(0.0, 1.0);
                let third = 0.6 * resonance * room;
                let wet = (1.0 - morph) * SQRT_2 / (1.0 + third * third).sqrt();
                [hz / double, wet, wet * third, morph, 0.0, 0.0, 0.0]
            }
            Self::Phaser => {
                let [a, b, c] = PHASER.map(|f| warped(f * hz));
                [a, b, c, 0.0, 0.0, 0.0, 1.0 / ratio(0.4, 6.0)]
            }
        }
    }

    /// How much louder a tone gets, as [`crate::filter_gain`]. For quiet tones, where the
    /// dirty ladders are clean; for the ring modulator all tones together that it makes.
    pub fn gain(self, set: Setting, hz: f32, sample_rate: f32) -> f32 {
        let c = self.coefficients(set, sample_rate);
        let one = Complex32::new(1.0, 0.0);
        let tone = (PI * hz / (2.0 * sample_rate)).tan();
        let band = |g: f32| {
            let w = tone / g;
            let top = Complex32::new(0.0, c[6] * w);
            top / (top + 1.0 - w * w)
        };
        match self {
            Self::Stages => 1.0,
            Self::Ladder12 | Self::Ladder24 | Self::Dirty12 | Self::Dirty24 => {
                let pole = one / Complex32::new(1.0, tone / c[0]);
                let two = pole * pole;
                let heard = if matches!(self, Self::Ladder24 | Self::Dirty24) {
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
            Self::RingMod => c[3].hypot(c[1].hypot(c[2]) / SQRT_2),
            Self::Vowel | Self::Formant => (0..3)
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
    /// Of the ring modulator, in cycles.
    phase: f32,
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
        self.phase = 0.0;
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

    /// Filters `len` samples in place, with the settings at the start and the end.
    pub fn run(
        &mut self,
        family: Family,
        ends: [Setting; 2],
        sample_rate: f32,
        sound: &mut [[f32; DOUBLE_BLOCK]; 2],
        len: usize,
    ) {
        let [start, end] = ends.map(|set| family.coefficients(set, sample_rate));
        let per_sample = 1.0 / len.max(1) as f32;
        let steps: Coefficients = std::array::from_fn(|i| (end[i] - start[i]) * per_sample);
        match family {
            Family::Stages => {}
            Family::Ladder12 => self.ladder::<1, false>(start, steps, sound, len),
            Family::Ladder24 => self.ladder::<3, false>(start, steps, sound, len),
            Family::Dirty12 => self.ladder::<1, true>(start, steps, sound, len),
            Family::Dirty24 => self.ladder::<3, true>(start, steps, sound, len),
            Family::RingMod => self.ring(start, steps, sound, len),
            Family::Vowel | Family::Formant => {
                self.each(start, steps, sound, len, |cells, side, c, x| {
                    let mut sum = 0.0;
                    for (i, cell) in cells.iter_mut().enumerate() {
                        sum += c[3 + i] * band(&mut cell[side], c[i], c[6], x);
                    }
                    sum
                })
            }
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

    /// Four poles, heard after pole number `AFTER` (from 0).
    fn ladder<const AFTER: usize, const DIRTY: bool>(
        &mut self,
        start: Coefficients,
        steps: Coefficients,
        sound: &mut [[f32; DOUBLE_BLOCK]; 2],
        len: usize,
    ) {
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
            if DIRTY {
                // However strong the feedback, what goes in stays small.
                x /= (1.0 + x * x).sqrt();
            }
            let mut heard = 0.0;
            for (i, state) in [a, b, c, d].into_iter().enumerate() {
                x = (g * x + *state) * part;
                *state = 2.0 * x - *state;
                if i == AFTER {
                    heard = x;
                }
            }
            heard
        });
    }

    fn ring(
        &mut self,
        [mut speed, mut wet, mut third, mut dry, ..]: Coefficients,
        steps: Coefficients,
        sound: &mut [[f32; DOUBLE_BLOCK]; 2],
        len: usize,
    ) {
        let [left, right] = sound;
        for (l, r) in left.iter_mut().zip(right).take(len) {
            let sine = (TAU * self.phase).sin();
            // sin 3x = 3 sin x - 4 sin³ x
            let factor = dry + sine * (wet + third * (3.0 - 4.0 * sine * sine));
            *l *= factor;
            *r *= factor;
            self.phase += speed;
            self.phase -= self.phase.floor();
            speed += steps[0];
            wet += steps[1];
            third += steps[2];
            dry += steps[3];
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
