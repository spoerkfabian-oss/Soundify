//! Frequency shifter: moves every tone by the same number of Hertz, so that harmonies become
//! bells and slow beats.
//!
//! Two chains of allpasses give the sound twice, a quarter of a round apart (coefficients by
//! O. Niemitalo). Turned by a sine and a cosine, only the shifted tones are left.

use super::parts::{blend, sine, DelayLine, Glide, Time};
use super::{Effect, EffectSettings};
use crate::halfband::{Decimator, Halfband, Interpolator, DOUBLE_BLOCK};
use crate::oscillator::StereoBlock;
use crate::CONTROL_BLOCK;

/// Names of the directions. The order is part of saved sounds: never reorder.
pub const SHIFTER_MODES: [&str; 4] = ["Up", "Down", "Stereo", "Ring"];

/// Longest way back to the input, in seconds.
const LONGEST: f32 = 0.5;
const SHORTEST: f32 = 0.0005;
/// The strongest feedback; every round moves the tones on, so it can be high.
const MOST_FEEDBACK: f32 = 0.95;
/// Below this sample rate the effect works at the double one: tones that are pushed over half
/// the sample rate would come back.
const HIGH_RATE: f32 = 80_000.0;

/// Settings of the frequency shifter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShifterSettings {
    /// Index into [`SHIFTER_MODES`]; the last one for unknown ones.
    pub mode: usize,
    /// How far the tones move, in Hertz.
    pub shift: f32,
    /// Share of the output that goes through again, 0 to 1.
    pub feedback: f32,
    /// Seconds until it does.
    pub delay: f32,
    /// Share of the shifted sound, 0 to 1.
    pub mix: f32,
}

impl ShifterSettings {
    /// Sign of the turned part per side: 1 moves tones up, -1 down, and without it (0) they
    /// go both ways.
    fn turns(&self) -> [f32; 2] {
        match self.mode {
            0 => [1.0; 2],
            1 => [-1.0; 2],
            2 => [1.0, -1.0],
            _ => [0.0; 2],
        }
    }
}

/// Squares of the coefficients of both chains.
const CHAINS: [[f32; 4]; 2] = [
    [0.479_400_86, 0.876_218_5, 0.976_597_6, 0.997_499_3],
    [0.161_758_5, 0.733_028_95, 0.945_349_7, 0.990_599_16],
];

/// Turns a sound into two that are a quarter of a round apart.
#[derive(Debug, Clone, Copy, Default)]
struct Quarter {
    /// Per chain and place, the last two samples. The first place is the input.
    last: [[[f32; 2]; 5]; 2],
    /// The first chain comes one sample late.
    late: f32,
}

impl Quarter {
    #[inline]
    fn run(&mut self, input: f32) -> [f32; 2] {
        let mut out = [input; 2];
        for ((x, last), squares) in out.iter_mut().zip(&mut self.last).zip(CHAINS) {
            let [first, rest @ ..] = last;
            let mut before = first[1];
            *first = [*x, first[0]];
            for (place, square) in rest.iter_mut().zip(squares) {
                let after = place[1];
                *x = square * (*x + after) - before;
                before = after;
                *place = [*x, place[0]];
            }
        }
        let [first, second] = out;
        [std::mem::replace(&mut self.late, first), second]
    }

    /// Tiny numbers would be slow to compute with.
    fn tidy(&mut self) {
        for x in self.last.iter_mut().flatten().flatten() {
            if x.abs() < 1.0e-15 {
                *x = 0.0;
            }
        }
    }
}

/// The effect.
#[derive(Debug, Clone)]
pub struct Shifter {
    halfband: Halfband,
    up: Interpolator,
    down: Decimator,
    quarters: [Quarter; 2],
    echo: DelayLine<2>,
    /// Rounds of the sine that turns the sound, 0 to 1.
    turn: f32,
    shift: Glide,
    sides: [Glide; 2],
    feedback: Glide,
    delay: Glide,
    mix: Glide,
}

impl Shifter {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            halfband: Halfband::new(),
            up: Interpolator::default(),
            down: Decimator::default(),
            quarters: Default::default(),
            echo: DelayLine::new(LONGEST, 2.0 * sample_rate),
            turn: 0.0,
            shift: Glide::default(),
            sides: Default::default(),
            feedback: Glide::default(),
            delay: Glide::default(),
            mix: Glide::default(),
        }
    }

    /// Shifts `time.len` samples.
    fn shift(&mut self, left: &mut [f32], right: &mut [f32], s: &ShifterSettings, time: &Time) {
        let rate = time.sample_rate;
        self.shift.follow(s.shift, time);
        for (side, turn) in self.sides.iter_mut().zip(s.turns()) {
            side.follow(turn, time);
        }
        self.feedback.follow(s.feedback * MOST_FEEDBACK, time);
        let delay = s.delay.clamp(SHORTEST, LONGEST) * rate;
        self.delay.follow(delay, &time.slowly(0.1));
        self.mix.follow(s.mix, time);
        for (l, r) in left.iter_mut().zip(right).take(time.len) {
            let turn = self.turn;
            self.turn = (turn + self.shift.next() / rate).fract();
            let (sin, cos) = (sine(turn), sine(turn + 0.25));
            let (feedback, delay) = (self.feedback.next(), self.delay.next());
            let mix = self.mix.next();
            let mut wet = [0.0; 2];
            let sides = self.quarters.iter_mut().zip(&mut self.sides);
            for (side, ((quarter, sign), dry)) in sides.zip([*l, *r]).enumerate() {
                let echo = self.echo.read(delay, side);
                let [still, turned] = quarter.run(dry + feedback * echo);
                wet[side] = still * cos + sign.next() * turned * sin;
            }
            self.echo.push(wet);
            *l = blend(*l, wet[0], mix);
            *r = blend(*r, wet[1], mix);
        }
        self.quarters.iter_mut().for_each(Quarter::tidy);
    }
}

impl Effect for Shifter {
    fn process(&mut self, settings: &EffectSettings, block: &mut StereoBlock, time: &Time) {
        let s = &settings.shifter;
        if time.sample_rate >= HIGH_RATE {
            let [left, right] = block;
            self.shift(left, right, s, time);
            return;
        }
        let double = Time {
            len: 2 * time.len,
            sample_rate: 2.0 * time.sample_rate,
            ..*time
        };
        let mut fast = [[0.0; DOUBLE_BLOCK]; 2];
        self.up.run(&self.halfband, block, time.len, &mut fast);
        let [left, right] = &mut fast;
        self.shift(left, right, s, &double);
        *block = [[0.0; CONTROL_BLOCK]; 2];
        self.down.add(&self.halfband, &fast, time.len, block);
    }

    fn clear(&mut self) {
        self.up = Interpolator::default();
        self.down = Decimator::default();
        self.quarters = Default::default();
        self.echo.clear();
    }
}
