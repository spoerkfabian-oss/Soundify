//! Frequency and ring modulation: the other oscillator shifts the phase of this one or
//! changes its loudness. Runs at the
//! double sample rate, because it adds harmonics.

use crate::halfband::{Decimator, Halfband, DOUBLE_BLOCK};
use crate::oscillator::{add_together, StereoBlock, UnisonVoice};
use crate::wavetable::{Reader, TableView, Wavetable};

/// A value that moves evenly during a block.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Ramp {
    /// Value at the start.
    pub from: f32,
    /// Value at the end.
    pub to: f32,
}

/// Phase shift in cycles that full modulation reaches, for a warp knob position.
pub fn fm_depth(amount: f32) -> f32 {
    // Squared for finer control over small amounts.
    amount * amount
}

/// Fastest phase change by the modulator, in cycles per sample at full depth. Modulators are
/// freed from harmonics until they stay below it. Low notes keep their buzz, high ones get
/// smoother.
const FASTEST_MODULATION: f32 = 0.25;
/// Harmonics of the carrier may reach this many cycles per sample. Above 1 they fold back at
/// the double rate, but land where the filter removes them.
const HIGHEST_CARRIER: f32 = 1.4;
/// Ring modulation moves everything up by as much as the modulator reaches.
const HIGHEST_RINGING_CARRIER: f32 = 0.9;

/// FM makes tones above the fastest pitch it reaches, in steps of the modulator's pitch. This
/// is how many steps are louder than about -60 dB. `root` is the cube root of the phase shift
/// in radians (a fit to the Bessel functions that describe the levels of these tones).
fn steps_above(root: f32) -> f32 {
    2.5 * root + 0.5
}

/// Largest phase shift in radians whose tones stay within `steps` steps of the modulator's
/// pitch.
fn largest_shift(steps: f32) -> f32 {
    // Solves x * x * x + steps_above(x) = steps with Newton's method. It starts above the
    // solution and comes closer from there.
    let room = (steps - steps_above(0.0)).max(0.0);
    let mut x = room.cbrt();
    for _ in 0..4 {
        x -= (x * x * x + 2.5 * x - room) / (3.0 * x * x + 2.5);
    }
    x.max(0.0).powi(3)
}

/// Largest depth in cycles whose tones stay within `steps` steps. `fastest` is the fastest
/// change by the modulator in cycles per sample, for a depth of one cycle.
fn largest_depth(steps: f32, modulator_pitch: f32, fastest: f32) -> f32 {
    // Radians times pitch is the fastest change in cycles per sample as well: the steepness
    // of a sine is 2 pi.
    let largest = largest_shift(steps) * modulator_pitch;
    (largest / fastest.max(1.0e-9)).min(1.0)
}

/// What one oscillator plays during a block.
#[derive(Debug, Clone, Copy)]
pub struct FmInput<'a> {
    /// The table that is heard and the position in it.
    pub carrier: (&'a Wavetable, Ramp),
    /// The table that shifts the phase and the position in it.
    pub modulator: (&'a Wavetable, Ramp),
    /// Phase shift in cycles.
    pub depth: Ramp,
    /// Strength of the ring modulation, if there is one.
    pub ring: Option<Ramp>,
    /// Pitch in cycles per sample.
    pub pitch: f32,
    /// Pitch of the modulator in cycles per sample.
    pub modulator_pitch: f32,
}

/// The state of frequency modulation in one oscillator of one note.
#[derive(Debug, Clone, Copy, Default)]
pub struct Fm {
    phase: u32,
    /// Mip levels used in the last block; none after a start or a switch.
    carrier_level: Option<usize>,
    modulator_level: Option<usize>,
    /// Limit of the depth at the end of the last block.
    last_limit: Option<f32>,
    output: Decimator,
}

/// Phase steps are signed fractions of the `u32` range.
#[inline]
fn shift(cycles: f32) -> u32 {
    (cycles * 4_294_967_296.0) as i64 as u32
}

impl Fm {
    /// Gets ready for a note that starts from silence.
    pub fn start(&mut self) {
        *self = Self::default();
    }

    /// Call when the tables were switched, while nothing is heard.
    pub fn forget_levels(&mut self) {
        self.carrier_level = None;
        self.modulator_level = None;
        self.last_limit = None;
    }

    /// Adds `len` samples (at most a control block) of all unison voices to `out`. Each
    /// voice has a phase, a pitch factor and gains at the start and at the end.
    pub fn render<'a>(
        &mut self,
        input: &FmInput,
        voices: impl Iterator<Item = UnisonVoice<'a>>,
        highest_ratio: f32,
        filter: &Halfband,
        len: usize,
        out: &mut StereoBlock,
    ) {
        let double = (2 * len).min(DOUBLE_BLOCK);
        let per_sample = 1.0 / double.max(1) as f32;
        let (carrier, carrier_position) = input.carrier;
        let (modulator, modulator_position) = input.modulator;

        let highest = if input.ring.is_some() {
            HIGHEST_RINGING_CARRIER
        } else {
            HIGHEST_CARRIER
        };
        let level = modulator.level_for_speed(input.modulator_pitch, FASTEST_MODULATION);
        let fastest = modulator.steepness(level) * input.modulator_pitch;
        // Like every wave, a modulator above half the sample rate is silent; it fades out
        // shortly before.
        let audible = ((0.5 - input.modulator_pitch) * 10.0).clamp(0.0, 1.0);
        // Even the fundamental of the carrier must not fold back.
        let modulator_pitch = input.modulator_pitch.max(1.0e-9);
        let steps = (highest - input.pitch * highest_ratio) / modulator_pitch;
        let limit = audible * largest_depth(steps, modulator_pitch, fastest);
        // The limit follows the pitch, which can move: a step would click.
        let depth = Ramp {
            from: input.depth.from * self.last_limit.replace(limit).unwrap_or(limit),
            to: input.depth.to * limit,
        };
        let reader = Reader::new(modulator, &mut self.modulator_level, level);
        let frame = |ramp: Ramp, view: &TableView| {
            let from = view.frame_position(ramp.from);
            (from, (view.frame_position(ramp.to) - from) * per_sample)
        };
        let step = shift(input.modulator_pitch * 0.5);
        let (mut position, position_step) = frame(modulator_position, &reader.new);
        let mut depth_now = depth.from;
        let depth_step = (depth.to - depth.from) * per_sample;
        let mut shifts = [0_u32; DOUBLE_BLOCK];
        let ring = input.ring.unwrap_or_default();
        let mut ring_now = ring.from;
        let ring_step = (ring.to - ring.from) * per_sample;
        let mut loudness = [1.0_f32; DOUBLE_BLOCK];
        let modulated = shifts.iter_mut().zip(&mut loudness).take(double);
        for (i, (s, loudness)) in modulated.enumerate() {
            let value = reader.read(self.phase, position, i as f32 * per_sample);
            *s = shift(value * depth_now);
            *loudness = 1.0 + ring_now * (value * audible - 1.0);
            ring_now += ring_step;
            self.phase = self.phase.wrapping_add(step);
            position += position_step;
            depth_now += depth_step;
        }

        let depth = depth.from.max(depth.to);
        let speed = (input.pitch * highest_ratio + fastest * depth).max(1.0e-9);
        let root = (highest / speed * fastest * depth / modulator_pitch).cbrt();
        let above = steps_above(root) * modulator_pitch;
        let level = carrier.level(speed * 0.5 / (highest - above).max(speed));
        let reader = Reader::new(carrier, &mut self.carrier_level, level);
        let (start, position_step) = frame(carrier_position, &reader.new);
        let mut mix = [[0.0; DOUBLE_BLOCK]; 2];
        let end = reader.new.frame_position(carrier_position.to);
        let frames = reader.new.between(start, end);
        // The usual case is computed in groups of samples.
        let frames = frames.filter(|_| !reader.is_changing());
        for mut voice in voices {
            if let Some(frames) = &frames {
                let morph = Ramp {
                    from: start - frames.frame,
                    to: end - frames.frame,
                };
                let step = shift(input.pitch * voice.ratio * 0.5);
                add_together(&mut voice, step, frames, morph, &shifts, double, &mut mix);
                continue;
            }
            let [left, right] = &mut mix;
            let UnisonVoice {
                phase,
                ratio,
                from,
                to,
            } = voice;
            let step = shift(input.pitch * ratio * 0.5);
            let mut position = start;
            let [mut gain_left, mut gain_right] = from;
            let step_left = (to[0] - from[0]) * per_sample;
            let step_right = (to[1] - from[1]) * per_sample;
            let samples = left.iter_mut().zip(right.iter_mut()).zip(&shifts);
            for (i, ((l, r), shift)) in samples.take(double).enumerate() {
                let at = phase.wrapping_add(*shift);
                let s = reader.read(at, position, i as f32 * per_sample);
                *l += s * gain_left;
                *r += s * gain_right;
                *phase = phase.wrapping_add(step);
                position += position_step;
                gain_left += step_left;
                gain_right += step_right;
            }
        }
        if input.ring.is_some() {
            for side in &mut mix {
                side.iter_mut().zip(&loudness).for_each(|(s, l)| *s *= l);
            }
        }
        self.output.add(filter, &mix, len, out);
    }

    /// Adds something else that was computed at the double rate.
    pub fn add(
        &mut self,
        filter: &Halfband,
        sound: &[[f32; DOUBLE_BLOCK]; 2],
        len: usize,
        out: &mut StereoBlock,
    ) {
        self.output.add(filter, sound, len, out);
    }

    /// Whether something played earlier still sounds.
    pub fn rings(&self) -> bool {
        self.output.rings()
    }

    /// Call when no frequency modulation is played: lets the filter ring out.
    pub fn finish(&mut self, filter: &Halfband, len: usize, out: &mut StereoBlock) {
        self.output.finish(filter, len, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    /// Computes FM with two sines at the largest allowed depth and measures the tones above
    /// the reach that the limit was computed for. Radians mixed up with cycles would show.
    #[test]
    fn the_largest_depth_makes_no_tones_above_the_reach() {
        let cycle: Vec<f32> = (0..2048).map(|i| (i as f32 / 2048.0 * TAU).sin()).collect();
        let sine = Wavetable::from_cycles("Sine", &[cycle]);
        let pitch = 0.001;
        let fastest = sine.steepness(sine.level_for_speed(pitch, FASTEST_MODULATION)) * pitch;
        for steps in [3_usize, 5, 8, 10] {
            let cycles = largest_depth(steps as f32, pitch, fastest);
            assert!(cycles < 1.0, "{steps} steps are not limited");
            // One turn of the modulator; the carrier stands still, so bin n is step n.
            let len = 256;
            let wave = |i: usize| {
                let turn = i as f32 / len as f32;
                TAU * cycles * (turn * TAU).sin()
            };
            let level = |bin: usize| {
                let (mut re, mut im) = (0.0, 0.0);
                for i in 0..len {
                    let at = wave(i) - TAU * (bin * i % len) as f32 / len as f32;
                    re += at.cos();
                    im += at.sin();
                }
                (re * re + im * im).sqrt() / len as f32
            };
            let above = (steps + 1..steps + 20).map(level).fold(0.0, f32::max);
            assert!(above < 0.002, "{steps} steps: {above}");
            // It is no more careful than needed.
            assert!(level(steps - 1) > 0.002, "{steps} steps");
        }
    }
}
