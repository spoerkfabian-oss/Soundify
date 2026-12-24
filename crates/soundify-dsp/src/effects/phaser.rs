//! Phaser: a chain of allpasses turns the phases of the sound, and together with the dry
//! sound some tones disappear. The place of these gaps moves.

use std::f32::consts::PI;

use super::parts::{blend, sine, tamed, Frame, Glide, Phase, Speed, Time};
use super::{Effect, EffectSettings};
use crate::oscillator::StereoBlock;

const STAGES: usize = 8;
/// Movement at full depth, in octaves to each side.
const MOST_OCTAVES: f32 = 3.0;
const MOST_FEEDBACK: f32 = 0.9;

/// Settings of the phaser.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhaserSettings {
    /// Speed of the movement.
    pub speed: Speed,
    /// Its width, 0 to 1.
    pub depth: f32,
    /// Its centre in Hertz.
    pub frequency: f32,
    /// How much of the output goes in again, 0 to 1.
    pub feedback: f32,
    /// How far the right side runs ahead, 0 to 1 (half a round).
    pub phase: f32,
    /// Share of the turned sound, 0 to 1. The gaps are deepest in the middle.
    pub mix: f32,
}

/// The effect.
#[derive(Debug, Clone, Default)]
pub struct Phaser {
    phase: Phase,
    /// Octaves above 1 Hertz.
    centre: Glide,
    depth: Glide,
    ahead: Glide,
    coefficients: [Glide; 2],
    feedback: Glide,
    mix: Glide,
    stages: [Frame; STAGES],
    last: Frame,
}

impl Effect for Phaser {
    fn process(&mut self, settings: &EffectSettings, block: &mut StereoBlock, time: &Time) {
        let s = &settings.phaser;
        self.centre.follow(s.frequency.max(1.0).log2(), time);
        self.depth.follow(s.depth * MOST_OCTAVES, time);
        self.ahead.follow(0.5 * s.phase, time);
        self.feedback.follow(s.feedback * MOST_FEEDBACK, time);
        self.mix.follow(s.mix, time);
        let phase = self.phase.advance(&s.speed, time);
        let ahead = [0.0, self.ahead.now()];
        for (coefficient, ahead) in self.coefficients.iter_mut().zip(ahead) {
            let octave = self.centre.now() + self.depth.now() * sine(phase + ahead);
            let part = (octave.exp2() / time.sample_rate).clamp(2.0e-4, 0.45);
            let t = (PI * part).tan();
            coefficient.aim((t - 1.0) / (t + 1.0), time);
        }
        // These are read once per block.
        self.centre.next_block(time);
        self.depth.next_block(time);
        self.ahead.next_block(time);

        let [left, right] = block;
        for (l, r) in left.iter_mut().zip(right).take(time.len) {
            let a = self.coefficients.each_mut().map(Glide::next);
            let (feedback, mix) = (self.feedback.next(), self.mix.next());
            let input = [*l, *r];
            for side in 0..2 {
                let mut x = input[side] + feedback * self.last[side];
                for stage in &mut self.stages {
                    // First-order allpass with one remembered number.
                    let y = a[side] * x + stage[side];
                    stage[side] = x - a[side] * y;
                    x = y;
                }
                self.last[side] = x;
            }
            let gain = tamed(feedback);
            *l = blend(*l, gain * self.last[0], mix);
            *r = blend(*r, gain * self.last[1], mix);
        }
    }

    fn clear(&mut self) {
        self.stages = Default::default();
        self.last = Default::default();
    }
}
