//! Reverb: a network of eight delays that feed each other (after J.-M. Jot), behind a few
//! allpasses that turn every sound into a dense cloud. The types differ in the lengths of the
//! delays, how far these move, and what goes in.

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

/// Names of the types. The order is part of saved sounds: never reorder.
pub const REVERB_TYPES: [&str; 4] = ["Hall", "Plate", "Vintage", "Shimmer"];

/// What makes a type.
#[derive(Debug, Clone, Copy)]
struct Character {
    /// Length of the delays, as a share of [`LENGTHS`].
    length: f32,
    /// Added to the strength of the allpasses.
    density: f32,
    /// How far the delays move in seconds, and rounds per second.
    swing: f32,
    speed: f32,
    /// Highest useful end of the high tones, as a share of what the knob says.
    dark: f32,
    /// Share of the sound an octave higher that goes in too.
    octave: f32,
}

const HALL: Character = Character {
    length: 1.0,
    density: 0.0,
    swing: SWING,
    speed: 0.6,
    dark: 1.0,
    octave: 0.0,
};
const CHARACTERS: [Character; REVERB_TYPES.len()] = [
    HALL,
    Character {
        length: 0.42,
        density: 0.08,
        ..HALL
    },
    Character {
        length: 0.8,
        density: -0.15,
        swing: MOST_SWING,
        speed: 0.9,
        dark: 0.6,
        ..HALL
    },
    Character {
        swing: 0.0006,
        octave: 1.0,
        ..HALL
    },
];
const MOST_SWING: f32 = 0.0012;

/// Plays a sound an octave higher: two readers run through its last moments at the double
/// speed, and one fades in while the other one jumps back.
#[derive(Debug, Clone)]
struct Octave {
    line: DelayLine<2>,
    /// Tones above a quarter of the sample rate would come back as false ones.
    limits: [Filter; 2],
    /// Way through the window, 0 to 1.
    way: f32,
}

/// Length of the window in seconds.
const WINDOW: f32 = 0.06;

impl Octave {
    fn new(sample_rate: f32) -> Self {
        Self {
            line: DelayLine::new(WINDOW, sample_rate),
            limits: Default::default(),
            way: 0.0,
        }
    }

    #[inline]
    fn run(&mut self, input: Frame, sample_rate: f32) -> Frame {
        let input = self.limits.iter_mut().fold(input, |x, limit| limit.run(x));
        self.line.push(input);
        let window = WINDOW * sample_rate;
        self.way = (self.way + 1.0 / window).fract();
        let mut out = [0.0; 2];
        for way in [self.way, (self.way + 0.5).fract()] {
            let loudness = 0.5 + 0.5 * sine(way - 0.25);
            let delay = 1.0 + (1.0 - way) * window;
            for (side, out) in out.iter_mut().enumerate() {
                *out += loudness * self.line.read(delay, side);
            }
        }
        out
    }

    fn clear(&mut self) {
        self.line.clear();
        self.limits.iter_mut().for_each(Filter::clear);
    }
}

/// Settings of the reverb.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReverbSettings {
    /// Index into [`REVERB_TYPES`]; the last one for unknown ones.
    pub kind: usize,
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
    /// The type in use. A new one is taken when the reverb has faded out.
    kind: usize,
    octave: Octave,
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
            kind: 0,
            octave: Octave::new(sample_rate),
            waiting: DelayLine::new(LONGEST_WAIT, sample_rate),
            wait: Glide::default(),
            low_cut: Filter::default(),
            diffusers: DIFFUSERS.map(|(seconds, _)| DelayLine::new(seconds, sample_rate)),
            lines: DelayLine::new(LENGTHS[LINES - 1] + 2.0 * MOST_SWING, sample_rate),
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
    fn diffuse(&mut self, mut x: Frame, density: f32, sample_rate: f32) -> Frame {
        for (line, (seconds, strength)) in self.diffusers.iter_mut().zip(DIFFUSERS) {
            let strength = strength + density;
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
        let kind = s.kind.min(REVERB_TYPES.len() - 1);
        if kind != self.kind && (time.coefficient >= 1.0 || self.mix.now() < 1.0e-3) {
            self.kind = kind;
            self.clear();
            // The new lengths apply at once.
            self.size = Glide::default();
        }
        let character = CHARACTERS[self.kind];
        let slow = time.slowly(0.15);
        self.wait
            .follow(s.wait.clamp(0.0, LONGEST_WAIT) * rate, &slow);
        let size = blend(SMALLEST, 1.0, s.size) * character.length;
        if self.size.now() <= 0.0 {
            self.size = Glide::at(size * rate);
        }
        self.size.follow(size * rate, &slow);
        let phase = self.phase.turn(character.speed, time);
        for (i, swing) in self.swings.iter_mut().enumerate() {
            let own = (phase + i as f32 / LINES as f32).fract();
            swing.aim(character.swing * rate * (1.0 + sine(own)), time);
        }
        for (gain, length) in self.gains.iter_mut().zip(LENGTHS) {
            let rounds = s.decay.max(0.05) / (length * size);
            gain.follow(10.0_f32.powf(-3.0 / rounds), time);
        }
        let damping = 1.0 - (-std::f32::consts::TAU * s.high_cut * character.dark / rate).exp();
        self.damping.follow(damping, time);
        self.low_cut
            .follow(&FilterShape::high_pass(s.low_cut, FLAT, rate), time);
        self.width.follow(s.width, time);
        self.mix
            .follow(if kind == self.kind { s.mix } else { 0.0 }, time);
        for limit in &mut self.octave.limits {
            limit.follow(&FilterShape::low_pass(0.17 * rate, FLAT, rate), time);
        }

        let [left, right] = block;
        for (l, r) in left.iter_mut().zip(right).take(time.len) {
            self.waiting.push(self.low_cut.run([*l, *r]));
            let wait = self.wait.next();
            let input = [self.waiting.read(wait, 0), self.waiting.read(wait, 1)];
            let mut input = input;
            if character.octave > 0.0 {
                let high = self.octave.run(input, rate);
                for (x, high) in input.iter_mut().zip(high) {
                    *x += character.octave * high;
                }
            }
            let input = self.diffuse(input, character.density, rate);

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
        self.octave.clear();
        self.diffusers.iter_mut().for_each(DelayLine::clear);
        self.lines.clear();
        self.dampers = [0.0; LINES];
    }
}
