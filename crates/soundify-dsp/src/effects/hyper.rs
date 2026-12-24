//! Hyper makes a sound wide and thick with copies that drift in pitch; Dimension widens it
//! with two short, opposite delays.

use super::parts::{blend, sine, DelayLine, Glide, Phase, Time};
use super::{Effect, EffectSettings};
use crate::oscillator::StereoBlock;

/// Most copies.
pub const MAX_COPIES: usize = 7;
/// Longest delay of a copy in seconds.
const LONGEST: f32 = 0.012;
/// Largest detuning of a copy, as a ratio: about 50 cents.
const MOST_DETUNE: f32 = 0.029;
/// Shortest and longest delay of Dimension in seconds.
const DIMENSION: (f32, f32) = (0.003, 0.022);

/// Settings of Hyper and Dimension.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HyperSettings {
    /// How fast the copies drift, in Hertz.
    pub rate: f32,
    /// How far, 0 to 1.
    pub detune: f32,
    /// Number of copies, 0 to [`MAX_COPIES`].
    pub copies: usize,
    /// Share of the copies, 0 to 1.
    pub mix: f32,
    /// Length of the delays of Dimension, 0 to 1.
    pub size: f32,
    /// Strength of Dimension, 0 to 1.
    pub dimension: f32,
}

/// The effect.
#[derive(Debug, Clone)]
pub struct Hyper {
    line: DelayLine<2>,
    phases: [Phase; MAX_COPIES],
    delays: [Glide; MAX_COPIES],
    gains: [Glide; MAX_COPIES],
    swing: Glide,
    mix: Glide,
    wide_line: DelayLine<2>,
    wide_phase: Phase,
    wide_delays: [Glide; 2],
    dimension: Glide,
}

impl Hyper {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            line: DelayLine::new(2.0 * LONGEST + 0.002, sample_rate),
            phases: Default::default(),
            delays: Default::default(),
            gains: Default::default(),
            swing: Glide::default(),
            mix: Glide::default(),
            wide_line: DelayLine::new(DIMENSION.1 + 0.002, sample_rate),
            wide_phase: Phase::default(),
            wide_delays: Default::default(),
            dimension: Glide::default(),
        }
    }
}

impl Effect for Hyper {
    fn process(&mut self, settings: &EffectSettings, block: &mut StereoBlock, time: &Time) {
        let s = &settings.hyper;
        let copies = s.copies.min(MAX_COPIES);
        let rate = s.rate.max(0.01);
        // A sine-shaped delay bends the pitch by its steepness.
        let swing = (s.detune * MOST_DETUNE / (std::f32::consts::TAU * rate)).min(LONGEST);
        self.swing.follow(swing, &time.slowly(0.05));
        self.swing.next_block(time);
        let swing = self.swing.now();
        let gain = 1.0 / (copies.max(1) as f32).sqrt();
        for i in 0..MAX_COPIES {
            let part = i as f32 / MAX_COPIES as f32;
            let phase = self.phases[i].turn(rate * (0.8 + 0.4 * part), time);
            let delay = 0.001 + swing * (1.0 + sine(phase + part));
            self.delays[i].aim(delay * time.sample_rate, time);
            self.gains[i].follow(if i < copies { gain } else { 0.0 }, time);
        }
        self.mix.follow(if copies > 0 { s.mix } else { 0.0 }, time);
        let base = blend(DIMENSION.0, DIMENSION.1, s.size);
        let drift = 0.0004 * sine(self.wide_phase.turn(0.4, time));
        let slow = time.slowly(0.05);
        for (glide, delay) in self
            .wide_delays
            .iter_mut()
            .zip([base + drift, 0.8 * base - drift])
        {
            glide.follow(delay * time.sample_rate, &slow);
        }
        self.dimension.follow(s.dimension, time);

        let [left, right] = block;
        for (l, r) in left.iter_mut().zip(right).take(time.len) {
            self.line.push([*l, *r]);
            let mut sum = [0.0; 2];
            let copies = self.delays.iter_mut().zip(&mut self.gains);
            for (i, (delay, gain)) in copies.enumerate() {
                let (delay, gain) = (delay.next(), gain.next());
                if gain > 0.0 {
                    // Every other copy leans to the left, the others to the right.
                    let near = i % 2;
                    sum[near] += gain * 1.2 * self.line.read(delay, near);
                    sum[1 - near] += gain * 0.5 * self.line.read(delay, 1 - near);
                }
            }
            let mix = self.mix.next();
            let dry = [blend(*l, sum[0], mix), blend(*r, sum[1], mix)];
            self.wide_line.push(dry);
            let [a, b] = self.wide_delays.each_mut().map(Glide::next);
            let wide = 0.7 * self.dimension.next();
            *l = dry[0] + wide * (self.wide_line.read(a, 0) - self.wide_line.read(b, 1));
            *r = dry[1] + wide * (self.wide_line.read(a, 1) - self.wide_line.read(b, 0));
        }
    }

    fn clear(&mut self) {
        self.line.clear();
        self.wide_line.clear();
    }
}
