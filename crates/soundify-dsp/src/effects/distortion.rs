//! Distortion with several curves.
//!
//! Every curve adds harmonics, and those above half the sample rate would come back as false
//! tones. Two things keep them away: the double sample rate, and not taking the curve at
//! single points but its average between two samples (antiderivative antialiasing; Parker,
//! Zavalishin and Le Bivic, 2016). Bit Crush and Downsample are meant to sound broken.

use super::parts::{blend, Filter, FilterShape, Frame, Glide, Time, FLAT};
use super::{Effect, EffectSettings};
use crate::halfband::{Decimator, Halfband, Interpolator, DOUBLE_BLOCK};
use crate::oscillator::StereoBlock;
use crate::CONTROL_BLOCK;

/// Names of the curves. The order is part of saved sounds: never reorder.
pub const DISTORTION_TYPES: [&str; 12] = [
    "Tube",
    "Soft Clip",
    "Hard Clip",
    "Diode",
    "Linear Fold",
    "Sine Fold",
    "Bit Crush",
    "Downsample",
    "Tape",
    "Fuzz",
    "Rectify",
    "Crossover",
];
const BIT_CRUSH: usize = 6;
const DOWNSAMPLE: usize = 7;

/// Amplification at the end of the drive knob, in decibels; less for the curves that fold or turn over,
/// because they add far more tones.
const MOST_DRIVE: f32 = 40.0;
const MOST_FOLD_DRIVE: f32 = 30.0;
/// The tube is not symmetrical: it works around this point of its curve.
const TUBE_BIAS: f64 = 0.3;
/// Where the lower side of Fuzz ends.
const FUZZ_LOW: f64 = 0.25;
/// Crossover is silent up to here.
const GAP: f64 = 0.15;
/// Inputs closer together than this are treated as one point.
const SAME: f64 = 1.0e-5;

/// Settings of the distortion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DistortionSettings {
    /// Index into [`DISTORTION_TYPES`]; the last one for unknown ones.
    pub kind: usize,
    /// Strength, 0 to 1.
    pub drive: f32,
    /// Tones above this many Hertz are softer in the distorted sound.
    pub tone: f32,
    /// Share of the distorted sound, 0 to 1.
    pub mix: f32,
}

/// Value of a curve.
fn curve(kind: usize, x: f64) -> f64 {
    match kind {
        0 => (x + TUBE_BIAS).tanh() - TUBE_BIAS.tanh(),
        1 => x / (1.0 + x * x).sqrt(),
        2 => x.clamp(-1.0, 1.0),
        3 if x > 0.0 => x / (1.0 + x),
        3 => x / (1.0 - 4.0 * x),
        4 => {
            let t = (x + 1.0).rem_euclid(4.0);
            if t < 2.0 {
                t - 1.0
            } else {
                3.0 - t
            }
        }
        8 => std::f64::consts::FRAC_2_PI * x.atan(),
        9 => x.clamp(-FUZZ_LOW, 1.0),
        10 => x.abs().min(1.0),
        11 => x - x.clamp(-GAP, GAP) - (x - x.clamp(-1.0 - GAP, 1.0 + GAP)),
        _ => x.sin(),
    }
}

/// Area under a line that stays level beyond `limit` on both sides.
fn clipped_area(x: f64, limit: f64) -> f64 {
    let x = x.abs();
    if x < limit {
        0.5 * x * x
    } else {
        limit * (x - 0.5 * limit)
    }
}

/// Area under a curve.
fn area(kind: usize, x: f64) -> f64 {
    match kind {
        0 => {
            let y = (x + TUBE_BIAS).abs();
            y + (-2.0 * y).exp().ln_1p() - std::f64::consts::LN_2 - x * TUBE_BIAS.tanh()
        }
        1 => (1.0 + x * x).sqrt(),
        2 if x.abs() > 1.0 => x.abs() - 0.5,
        2 => 0.5 * x * x,
        3 if x > 0.0 => x - x.ln_1p(),
        3 => -0.25 * x - (-4.0 * x).ln_1p() / 16.0,
        4 => {
            let t = (x + 1.0).rem_euclid(4.0);
            if t < 2.0 {
                0.5 * (t - 1.0).powi(2)
            } else {
                1.0 - 0.5 * (t - 3.0).powi(2)
            }
        }
        8 => std::f64::consts::FRAC_2_PI * (x * x.atan() - 0.5 * (x * x).ln_1p()),
        9 if x > 0.0 => clipped_area(x, 1.0),
        9 => clipped_area(x, FUZZ_LOW),
        10 => clipped_area(x, 1.0) * x.signum(),
        11 => clipped_area(x, 1.0 + GAP) - clipped_area(x, GAP),
        _ => -x.cos(),
    }
}

/// The input before, and the area up to it.
#[derive(Debug, Clone, Copy, Default)]
struct Shaper {
    x: f64,
    area: f64,
}

impl Shaper {
    /// Average of the curve between the input before and this one.
    #[inline]
    fn run(&mut self, kind: usize, x: f32) -> f32 {
        let x = f64::from(x);
        let area = area(kind, x);
        let way = x - self.x;
        let y = if way.abs() < SAME {
            curve(kind, 0.5 * (x + self.x))
        } else {
            (area - self.area) / way
        };
        *self = Self { x, area };
        y as f32
    }
}

/// The effect.
#[derive(Debug, Clone)]
pub struct Distortion {
    halfband: Halfband,
    up: Interpolator,
    down: Decimator,
    /// The curve in use. A new one is taken when the distorted sound has faded out.
    kind: usize,
    shapers: [Shaper; 2],
    before: Frame,
    /// For Downsample: the sample that is held, and for how much longer.
    held: Frame,
    hold: f32,
    /// Inputs of the curve per second.
    rate: f32,
    /// Removes the constant part that uneven curves add.
    centre: Filter,
    tone: Filter,
    drive: Glide,
    gain: Glide,
    mix: Glide,
}

impl Distortion {
    pub fn new() -> Self {
        Self {
            halfband: Halfband::new(),
            up: Interpolator::default(),
            down: Decimator::default(),
            kind: 0,
            shapers: Default::default(),
            before: Default::default(),
            held: Default::default(),
            hold: 0.0,
            rate: 0.0,
            centre: Filter::default(),
            tone: Filter::default(),
            drive: Glide::default(),
            gain: Glide::default(),
            mix: Glide::default(),
        }
    }

    /// One sample at the double rate through the curve. `drive` from 0 to 1.
    #[inline]
    fn shape(&mut self, input: Frame, drive: f32, gain: f32) -> Frame {
        match self.kind {
            BIT_CRUSH => {
                // From 12 bits down to 4.5, where a single note is still heard.
                let steps = (11.0 - 7.5 * drive).exp2();
                input.map(|x| (x * steps).round() / steps)
            }
            DOWNSAMPLE => {
                self.hold -= 1.0;
                if self.hold <= 0.0 {
                    // From 48 kHz down to 750 Hz, at every sample rate.
                    let samples = self.rate / 48_000.0 * (6.0 * drive).exp2();
                    self.hold = (self.hold + samples).max(0.0);
                    self.held = input;
                }
                self.held
            }
            kind => {
                let [l, r] = &mut self.shapers;
                [l.run(kind, gain * input[0]), r.run(kind, gain * input[1])]
            }
        }
    }
}

impl Effect for Distortion {
    fn process(&mut self, settings: &EffectSettings, block: &mut StereoBlock, time: &Time) {
        let s = &settings.distortion;
        let kind = s.kind.min(DISTORTION_TYPES.len() - 1);
        if kind != self.kind && (time.coefficient >= 1.0 || self.mix.now() < 1.0e-3) {
            self.kind = kind;
            self.shapers = self.before.map(|x| {
                let x = f64::from(self.gain.now() * x);
                Shaper {
                    x,
                    area: area(kind, x),
                }
            });
        }
        let double = &Time {
            len: 2 * time.len,
            sample_rate: 2.0 * time.sample_rate,
            ..*time
        };
        self.drive.follow(s.drive, double);
        let most = match self.kind {
            4 | 5 | 10 => MOST_FOLD_DRIVE,
            _ => MOST_DRIVE,
        };
        let gain = 10.0_f32.powf(s.drive * most / 20.0);
        self.gain.follow(gain, double);
        let mix = if kind == self.kind { s.mix } else { 0.0 };
        self.mix.follow(mix, double);
        let rate = double.sample_rate;
        self.rate = rate;
        self.tone
            .follow(&FilterShape::low_pass(s.tone, FLAT, rate), double);
        self.centre
            .follow(&FilterShape::high_pass(8.0, FLAT, rate), double);

        let mut fast = [[0.0; DOUBLE_BLOCK]; 2];
        self.up.run(&self.halfband, block, time.len, &mut fast);
        let [left, right] = &mut fast;
        for (l, r) in left.iter_mut().zip(right).take(double.len) {
            let input = [*l, *r];
            let (drive, gain, mix) = (self.drive.next(), self.gain.next(), self.mix.next());
            let wet = self.shape(input, drive, gain);
            let wet = self.centre.run(wet);
            let wet = self.tone.run(wet);
            // The average between two samples comes half a sample late; so must the dry sound.
            let late = !matches!(self.kind, BIT_CRUSH | DOWNSAMPLE);
            let before = std::mem::replace(&mut self.before, input);
            let dry = |side: usize| {
                if late {
                    0.5 * (input[side] + before[side])
                } else {
                    input[side]
                }
            };
            *l = blend(dry(0), wet[0], mix);
            *r = blend(dry(1), wet[1], mix);
        }
        *block = [[0.0; CONTROL_BLOCK]; 2];
        self.down.add(&self.halfband, &fast, time.len, block);
    }

    fn clear(&mut self) {
        let (halfband, kind) = (self.halfband, self.kind);
        let (drive, gain, mix) = (self.drive, self.gain, self.mix);
        *self = Self {
            halfband,
            kind,
            drive,
            gain,
            mix,
            shapers: [Shaper {
                x: 0.0,
                area: area(kind, 0.0),
            }; 2],
            ..Self::new()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_area_belongs_to_its_curve() {
        for (kind, name) in DISTORTION_TYPES.iter().enumerate() {
            if matches!(kind, BIT_CRUSH | DOWNSAMPLE) {
                continue;
            }
            for i in -400..400 {
                let x = f64::from(i) * 0.0201 + 0.003;
                let h = 1.0e-5;
                let slope = (area(kind, x + h) - area(kind, x - h)) / (2.0 * h);
                let y = curve(kind, x);
                assert!((slope - y).abs() < 1.0e-4, "{name} at {x}: {slope}, {y}");
                assert!(y.abs() <= 1.3, "{name} at {x}: {y}");
            }
        }
    }
}
