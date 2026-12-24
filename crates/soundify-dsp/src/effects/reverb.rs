//! Reverb: a network of eight delays that feed each other (after J.-M. Jot), behind a few
//! allpasses that turn every sound into a dense cloud.

use super::parts::{blend, sine, DelayLine, Filter, FilterShape, Frame, Glide, Phase, Time, FLAT};
use super::{Effect, EffectSettings};
use crate::oscillator::StereoBlock;

const LINES: usize = 8;
/// Lengths of the delays in the largest room, in seconds. They have no common divisor, so
/// that the echoes do not pile up.
const LENGTHS: [f32; LINES] = [
    0.0533, 0.0617, 0.0719, 0.0823, 0.0947, 0.1069, 0.1187, 0.1373,
];
/// The smallest room, as a share of the largest.
const SMALLEST: f32 = 0.12;
/// Delays of the allpasses in seconds, and their strength.
const DIFFUSERS: [(f32, f32); 4] = [(0.0047, 0.7), (0.0036, 0.7), (0.0127, 0.6), (0.0093, 0.6)];
/// Longest wait before the reverb.
const LONGEST_WAIT: f32 = 0.25;
/// How far the delays move, in seconds. It keeps single tones from ringing.
const SWING: f32 = 0.0002;
/// Makes the reverb about as loud as the sound that goes in.
const LEVEL: f32 = 0.42;

/// Settings of the reverb.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReverbSettings {
    /// Size of the room, 0 to 1.
    pub size: f32,
    /// Time until the reverb is 60 dB softer, in seconds.
    pub decay: f32,
    /// Wait before the reverb, in seconds.
    pub wait: f32,
    /// Tones below this many Hertz get no reverb.
    pub low_cut: f32,
    /// Tones above this many Hertz die away faster.
    pub high_cut: f32,
    /// 0 is mono, 1 full stereo.
    pub width: f32,
    /// Share of the reverb, 0 to 1.
    pub mix: f32,
}

/// The effect.
#[derive(Debug, Clone)]
pub struct Reverb {
    waiting: DelayLine<2>,
    wait: Glide,
    low_cut: Filter,
    diffusers: [DelayLine<2>; DIFFUSERS.len()],
    lines: DelayLine<LINES>,
    size: Glide,
    swings: [Glide; LINES],
    phase: Phase,
    /// Loudness that is left after one round.
    gains: [Glide; LINES],
    dampers: [f32; LINES],
    damping: Glide,
    width: Glide,
    mix: Glide,
}

impl Reverb {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            waiting: DelayLine::new(LONGEST_WAIT, sample_rate),
            wait: Glide::default(),
            low_cut: Filter::default(),
            diffusers: DIFFUSERS.map(|(seconds, _)| DelayLine::new(seconds, sample_rate)),
            lines: DelayLine::new(LENGTHS[LINES - 1] + 2.0 * SWING, sample_rate),
            size: Glide::default(),
            swings: Default::default(),
            phase: Phase::default(),
            gains: Default::default(),
            dampers: [0.0; LINES],
            damping: Glide::default(),
            width: Glide::default(),
            mix: Glide::default(),
        }
    }

    /// One sample through the allpasses.
    #[inline]
    fn diffuse(&mut self, mut x: Frame, sample_rate: f32) -> Frame {
        for (line, (seconds, strength)) in self.diffusers.iter_mut().zip(DIFFUSERS) {
            let delay = seconds * sample_rate;
            let old = [line.read(delay, 0), line.read(delay, 1)];
            let new = [x[0] - strength * old[0], x[1] - strength * old[1]];
            line.push(new);
            x = [old[0] + strength * new[0], old[1] + strength * new[1]];
        }
        x
    }
}

impl Effect for Reverb {
    fn process(&mut self, settings: &EffectSettings, block: &mut StereoBlock, time: &Time) {
        let s = &settings.reverb;
        let rate = time.sample_rate;
        let slow = time.slowly(0.15);
        self.wait
            .follow(s.wait.clamp(0.0, LONGEST_WAIT) * rate, &slow);
        let size = blend(SMALLEST, 1.0, s.size);
        self.size.follow(size * rate, &slow);
        let phase = self.phase.turn(0.6, time);
        for (i, swing) in self.swings.iter_mut().enumerate() {
            let own = (phase + i as f32 / LINES as f32).fract();
            swing.aim(SWING * rate * (1.0 + sine(own)), time);
        }
        for (gain, length) in self.gains.iter_mut().zip(LENGTHS) {
            let rounds = s.decay.max(0.05) / (length * size);
            gain.follow(10.0_f32.powf(-3.0 / rounds), time);
        }
        let damping = 1.0 - (-std::f32::consts::TAU * s.high_cut / rate).exp();
        self.damping.follow(damping, time);
        self.low_cut
            .follow(&FilterShape::high_pass(s.low_cut, FLAT, rate), time);
        self.width.follow(s.width, time);
        self.mix.follow(s.mix, time);

        let [left, right] = block;
        for (l, r) in left.iter_mut().zip(right).take(time.len) {
            self.waiting.push(self.low_cut.run([*l, *r]));
            let wait = self.wait.next();
            let input = [self.waiting.read(wait, 0), self.waiting.read(wait, 1)];
            let input = self.diffuse(input, rate);

            let (size, damping) = (self.size.next(), self.damping.next());
            let mut out = [0.0; 2];
            let mut sum = 0.0;
            for i in 0..LINES {
                let delay = LENGTHS[i] * size + self.swings[i].next();
                let heard = self.lines.read(delay, i);
                let damper = &mut self.dampers[i];
                *damper += damping * (heard * self.gains[i].next() - *damper);
                sum += *damper;
                // Two delays each with the same sign, so that left and right differ.
                let sign = if i / 2 % 2 == 0 { 1.0 } else { -1.0 };
                out[i % 2] += sign * heard;
            }
            // Every delay gets a mixture of all; together they neither gain nor lose.
            let share = sum * 2.0 / LINES as f32;
            let mut next = self.dampers;
            for (i, x) in next.iter_mut().enumerate() {
                *x = *x - share + 0.5 * input[i % 2];
            }
            self.lines.push(next);

            let middle = 0.5 * (out[0] + out[1]);
            let (width, mix) = (self.width.next(), self.mix.next());
            *l = blend(*l, LEVEL * blend(middle, out[0], width), mix);
            *r = blend(*r, LEVEL * blend(middle, out[1], width), mix);
        }
    }

    fn clear(&mut self) {
        self.waiting.clear();
        self.low_cut.clear();
        self.diffusers.iter_mut().for_each(DelayLine::clear);
        self.lines.clear();
        self.dampers = [0.0; LINES];
    }
}
