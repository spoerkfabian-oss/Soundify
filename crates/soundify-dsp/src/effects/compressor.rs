//! Compressor: makes loud parts softer. With three bands it also lifts quiet parts, so that
//! everything comes to the front.

use super::parts::{blend, Filter, FilterShape, Frame, Glide, Time, FLAT};
use super::{Effect, EffectSettings};
use crate::oscillator::StereoBlock;

const BANDS: usize = 3;
/// Where the bands meet, in Hertz.
const CROSSOVERS: [f32; 2] = [120.0, 2_500.0];
/// With bands: parts this much below the threshold are lifted, at most by so much.
const LIFT_BELOW: f32 = 6.0;
const MOST_LIFT: f32 = 18.0;
/// Below this level nothing is lifted, or noise would come up in pauses.
const FLOOR: f32 = -72.0;
const FLOOR_SLOPE: f32 = 12.0;

/// Settings of the compressor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompressorSettings {
    /// Works on three bands.
    pub multiband: bool,
    /// Level above which it works, linear.
    pub threshold: f32,
    /// How many decibels more input make one decibel more output.
    pub ratio: f32,
    /// Seconds until it reacts to louder sound.
    pub attack: f32,
    /// Seconds until it lets go.
    pub release: f32,
    /// Gain afterwards, linear.
    pub gain: f32,
    /// Gain of the low, middle and high band, linear.
    pub bands: [f32; BANDS],
    /// Strength, 0 to 1.
    pub mix: f32,
}

fn decibels(level: f32) -> f32 {
    20.0 * level.max(1.0e-6).log10()
}

/// Follows how loud a sound is.
#[derive(Debug, Clone, Copy, Default)]
struct Level {
    peak: f32,
    level: f32,
}

impl Level {
    #[inline]
    fn next(&mut self, [l, r]: Frame, attack: f32, release: f32) -> f32 {
        self.peak = l.abs().max(r.abs()).max(self.peak * release);
        self.level += (self.peak - self.level) * attack;
        self.level
    }
}

/// How the gain depends on the level.
#[derive(Debug, Clone, Copy)]
struct Law {
    /// In decibels.
    threshold: f32,
    /// 0 for no compression, 1 for a limiter.
    slope: f32,
    lifts: bool,
}

impl Law {
    /// Change of the gain in decibels.
    fn gain(&self, level: f32) -> f32 {
        let level = decibels(level);
        let over = (level - self.threshold).max(0.0);
        let under = (self.threshold - LIFT_BELOW - level).max(0.0);
        let lift = if self.lifts {
            let audible = ((level - FLOOR) / FLOOR_SLOPE).clamp(0.0, 1.0);
            (0.5 * self.slope * under).min(MOST_LIFT) * audible
        } else {
            0.0
        };
        lift - self.slope * over
    }
}

/// Splits a sound into three bands that together are as loud as before.
#[derive(Debug, Clone, Copy, Default)]
struct Splitter {
    /// Twice each, for steep slopes.
    low: [Filter; 2],
    high: [Filter; 2],
    /// Turns the low band as the second crossover turns the others.
    turn: Filter,
    middle: [Filter; 2],
    top: [Filter; 2],
}

impl Splitter {
    fn follow(&mut self, time: &Time) {
        let rate = time.sample_rate;
        let [first, second] = CROSSOVERS;
        let all = |filters: &mut [Filter], shape: FilterShape| {
            filters.iter_mut().for_each(|f| f.follow(&shape, time));
        };
        all(&mut self.low, FilterShape::low_pass(first, FLAT, rate));
        all(&mut self.high, FilterShape::high_pass(first, FLAT, rate));
        all(&mut self.middle, FilterShape::low_pass(second, FLAT, rate));
        all(&mut self.top, FilterShape::high_pass(second, FLAT, rate));
        self.turn
            .follow(&FilterShape::all_pass(second, FLAT, rate), time);
    }

    #[inline]
    fn run(&mut self, x: Frame) -> [Frame; BANDS] {
        let twice = |filters: &mut [Filter; 2], x| {
            let [a, b] = filters;
            b.run(a.run(x))
        };
        let low = twice(&mut self.low, x);
        let high = twice(&mut self.high, x);
        [
            self.turn.run(low),
            twice(&mut self.middle, high),
            twice(&mut self.top, high),
        ]
    }
}

/// The effect.
#[derive(Debug, Clone, Default)]
pub struct Compressor {
    /// 0 for one band, 1 for three.
    split: Glide,
    splitter: Splitter,
    level: Level,
    levels: [Level; BANDS],
    threshold: Glide,
    slope: Glide,
    gain: Glide,
    bands: [Glide; BANDS],
    mix: Glide,
}

impl Effect for Compressor {
    fn process(&mut self, settings: &EffectSettings, block: &mut StereoBlock, time: &Time) {
        let s = &settings.compressor;
        let share = |seconds: f32| 1.0 - (-1.0 / (seconds.max(1.0e-5) * time.sample_rate)).exp();
        let (attack, release) = (share(s.attack), 1.0 - share(s.release));
        if s.multiband && self.split.now() <= 0.0 {
            // It was not in use before.
            self.splitter = Splitter::default();
            self.levels = Default::default();
            let jump = Time {
                coefficient: 1.0,
                ..*time
            };
            self.splitter.follow(&jump);
        }
        self.split.follow(if s.multiband { 1.0 } else { 0.0 }, time);
        self.threshold.follow(decibels(s.threshold), time);
        self.slope.follow(1.0 - 1.0 / s.ratio.max(1.0), time);
        self.gain.follow(s.gain, time);
        self.mix.follow(s.mix, time);
        for (glide, gain) in self.bands.iter_mut().zip(s.bands) {
            glide.follow(gain, time);
        }
        let three = s.multiband || self.split.now() > 0.0;
        if three {
            self.splitter.follow(time);
        }

        let [left, right] = block;
        for (l, r) in left.iter_mut().zip(right).take(time.len) {
            let input = [*l, *r];
            let (split, gain, mix) = (self.split.next(), self.gain.next(), self.mix.next());
            let mut law = Law {
                threshold: self.threshold.next(),
                slope: self.slope.next(),
                lifts: false,
            };
            // The unchanged part goes the same way as the changed one, so that nothing
            // cancels out.
            let total =
                |change: f32, own: f32| blend(1.0, 10.0_f32.powf(change / 20.0) * own * gain, mix);
            let mut out = [0.0; 2];
            if split < 1.0 {
                let level = self.level.next(input, attack, release);
                let gain = total(law.gain(level), 1.0) * (1.0 - split);
                out = input.map(|x| x * gain);
            }
            if three {
                law.lifts = true;
                let bands = self.splitter.run(input);
                let parts = self.levels.iter_mut().zip(&mut self.bands);
                for (band, (level, own)) in bands.into_iter().zip(parts) {
                    let level = level.next(band, attack, release);
                    let gain = total(law.gain(level), own.next()) * split;
                    out[0] += band[0] * gain;
                    out[1] += band[1] * gain;
                }
            }
            [*l, *r] = out;
        }
    }

    fn clear(&mut self) {
        self.level = Level::default();
        self.levels = Default::default();
        self.splitter = Splitter::default();
    }
}
