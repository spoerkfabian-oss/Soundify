//! Frequency modulation: the other oscillator shifts the phase of this one. Runs at the
//! double sample rate, because it adds harmonics.

use crate::halfband::{Decimator, Halfband, DOUBLE_BLOCK};
use crate::oscillator::{Gains, StereoBlock};
use crate::wavetable::Wavetable;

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

/// What one oscillator plays during a block.
#[derive(Debug, Clone, Copy)]
pub struct FmInput<'a> {
    /// The table that is heard and the position in it.
    pub carrier: (&'a Wavetable, Ramp),
    /// The table that shifts the phase and the position in it.
    pub modulator: (&'a Wavetable, Ramp),
    /// Phase shift in cycles.
    pub depth: Ramp,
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
    output: Decimator,
}

/// Reads a table while it changes from one mip level to another. Changing at once would
/// click.
struct Reader<'a> {
    old: Option<crate::wavetable::TableView<'a>>,
    new: crate::wavetable::TableView<'a>,
}

impl<'a> Reader<'a> {
    fn new(table: &'a Wavetable, last: &mut Option<usize>, level: usize) -> Self {
        let old = last.replace(level).filter(|l| *l != level);
        Self {
            old: old.map(|l| table.view_level(l)),
            new: table.view_level(level),
        }
    }

    #[inline]
    fn read(&self, phase: u32, frame: f32, progress: f32) -> f32 {
        let new = self.new.read(phase, frame);
        match &self.old {
            None => new,
            Some(old) => {
                let old = old.read(phase, frame);
                old + (new - old) * progress
            }
        }
    }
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
    }

    /// Adds `len` samples (at most a control block) of all unison voices to `out`. Each
    /// voice has a phase, a pitch factor and gains at the start and at the end.
    pub fn render<'a>(
        &mut self,
        input: &FmInput,
        voices: impl Iterator<Item = (&'a mut u32, f32, Gains, Gains)>,
        highest_ratio: f32,
        filter: &Halfband,
        len: usize,
        out: &mut StereoBlock,
    ) {
        let double = (2 * len).min(DOUBLE_BLOCK);
        let per_sample = 1.0 / double.max(1) as f32;
        let (carrier, carrier_position) = input.carrier;
        let (modulator, modulator_position) = input.modulator;

        let level = modulator.level_for_speed(input.modulator_pitch, FASTEST_MODULATION);
        let fastest = modulator.steepness(level) * input.modulator_pitch;
        // Like every wave, a modulator above half the sample rate is silent; it fades out
        // shortly before.
        let audible = ((0.5 - input.modulator_pitch) * 10.0).clamp(0.0, 1.0);
        // Even the fundamental of the carrier must not fold back.
        let modulator_pitch = input.modulator_pitch.max(1.0e-9);
        let steps = (HIGHEST_CARRIER - input.pitch * highest_ratio) / modulator_pitch;
        let largest = largest_shift(steps) * modulator_pitch;
        let limit = audible * (largest / fastest.max(1.0e-9)).min(1.0);
        let reader = Reader::new(modulator, &mut self.modulator_level, level);
        let frame = |ramp: Ramp, view: &crate::wavetable::TableView| {
            let from = view.frame_position(ramp.from);
            (from, (view.frame_position(ramp.to) - from) * per_sample)
        };
        let step = shift(input.modulator_pitch * 0.5);
        let (mut position, position_step) = frame(modulator_position, &reader.new);
        let mut depth = input.depth.from * limit;
        let depth_step = (input.depth.to - input.depth.from) * limit * per_sample;
        let mut shifts = [0_u32; DOUBLE_BLOCK];
        for (i, s) in shifts.iter_mut().take(double).enumerate() {
            let value = reader.read(self.phase, position, i as f32 * per_sample);
            *s = shift(value * depth);
            self.phase = self.phase.wrapping_add(step);
            position += position_step;
            depth += depth_step;
        }

        let depth = input.depth.from.max(input.depth.to) * limit;
        let speed = (input.pitch * highest_ratio + fastest * depth).max(1.0e-9);
        let root = (HIGHEST_CARRIER / speed * fastest * depth / modulator_pitch).cbrt();
        let above = steps_above(root) * modulator_pitch;
        let level = carrier.level(speed * 0.5 / (HIGHEST_CARRIER - above).max(speed));
        let reader = Reader::new(carrier, &mut self.carrier_level, level);
        let (start, position_step) = frame(carrier_position, &reader.new);
        let mut mix = [[0.0; DOUBLE_BLOCK]; 2];
        let [left, right] = &mut mix;
        for (phase, ratio, from, to) in voices {
            if from == [0.0; 2] && to == [0.0; 2] {
                continue;
            }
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
        self.output.add(filter, &mix, len, out);
    }

    /// Call when no frequency modulation is played: lets the filter ring out.
    pub fn finish(&mut self, filter: &Halfband, len: usize, out: &mut StereoBlock) {
        self.output.finish(filter, len, out);
    }
}
