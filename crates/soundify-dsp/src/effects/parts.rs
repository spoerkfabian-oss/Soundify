//! Building blocks of the effects.

use std::f32::consts::PI;

/// Left and right.
pub type Frame = [f32; 2];

/// Length and surroundings of a block.
#[derive(Debug, Clone, Copy)]
pub struct Time {
    /// Samples, at least 1.
    pub len: usize,
    /// Samples per second.
    pub sample_rate: f32,
    /// Quarter notes per minute.
    pub tempo: f32,
    /// How far to move towards the settings (1 = jump).
    pub coefficient: f32,
}

impl Time {
    /// The same for a slower movement that takes about `seconds`.
    pub fn slowly(self, seconds: f32) -> Self {
        let slow = 1.0 - (-(self.len as f32) / (seconds * self.sample_rate)).exp();
        let jump = self.coefficient >= 1.0;
        Self {
            coefficient: if jump { 1.0 } else { slow },
            ..self
        }
    }
}

/// A value that moves evenly during a block.
#[derive(Debug, Clone, Copy, Default)]
pub struct Glide {
    value: f32,
    step: f32,
}

impl Glide {
    /// Stands still at a value.
    pub fn at(value: f32) -> Self {
        Self { value, step: 0.0 }
    }

    /// Moves towards `target` in the next block, as far as the coefficient says.
    pub fn follow(&mut self, target: f32, time: &Time) {
        let rest = target - self.value;
        if time.coefficient >= 1.0 || rest.abs() < 1.0e-6 * target.abs().max(1.0) {
            *self = Self {
                value: target,
                step: 0.0,
            };
        } else {
            self.step = rest * time.coefficient / time.len as f32;
        }
    }

    /// Reaches `goal` at the end of the next block.
    pub fn aim(&mut self, goal: f32, time: &Time) {
        if time.coefficient >= 1.0 {
            self.value = goal;
        }
        if (goal - self.value).abs() < 1.0e-6 {
            self.value = goal;
        }
        self.step = (goal - self.value) / time.len as f32;
    }

    /// The value for the next sample.
    #[inline]
    pub fn next(&mut self) -> f32 {
        self.value += self.step;
        self.value
    }

    /// Goes on by a whole block, for values that are needed only once in it.
    pub fn next_block(&mut self, time: &Time) {
        self.value += self.step * time.len as f32;
    }

    /// Whether it stands still at `value`.
    pub fn is_steady_at(&self, value: f32) -> bool {
        self.step == 0.0 && self.value == value
    }

    /// The value now.
    pub fn now(&self) -> f32 {
        self.value
    }
}

/// `a` at 0, `b` at 1.
#[inline]
pub fn blend(a: f32, b: f32, amount: f32) -> f32 {
    a + (b - a) * amount
}

/// Gain for the output of a loop with `feedback`, so that it stays about as loud.
#[inline]
pub fn tamed(feedback: f32) -> f32 {
    (1.0 - feedback * feedback).max(0.0).sqrt()
}

/// Speed of a movement: in Hertz, or as a length in quarter notes that follows the tempo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Speed {
    /// Follows the tempo.
    pub synced: bool,
    /// Rounds per second, if not.
    pub hertz: f32,
    /// Quarter notes per round, if so.
    pub beats: f32,
}

impl Speed {
    fn rounds_per_second(&self, tempo: f32) -> f32 {
        if self.synced {
            tempo / 60.0 / self.beats.max(1.0e-3)
        } else {
            self.hertz
        }
    }
}

/// Runs in rounds from 0 to 1.
#[derive(Debug, Clone, Copy, Default)]
pub struct Phase(f32);

impl Phase {
    /// Goes on by a block and returns where it stands at its end.
    pub fn advance(&mut self, speed: &Speed, time: &Time) -> f32 {
        self.turn(speed.rounds_per_second(time.tempo), time)
    }

    /// The same at a fixed speed.
    pub fn turn(&mut self, hertz: f32, time: &Time) -> f32 {
        self.0 = (self.0 + hertz * time.len as f32 / time.sample_rate).fract();
        self.0
    }
}

/// A sine of a phase, from -1 to 1.
pub fn sine(phase: f32) -> f32 {
    (2.0 * PI * phase).sin()
}

/// Remembers the last samples of `N` channels.
#[derive(Debug, Clone)]
pub struct DelayLine<const N: usize> {
    samples: Vec<[f32; N]>,
    /// Place of the newest sample.
    newest: usize,
    /// Number of samples since it was cleared.
    filled: usize,
}

impl<const N: usize> DelayLine<N> {
    /// Room for `seconds`. Allocates.
    pub fn new(seconds: f32, sample_rate: f32) -> Self {
        let needed = (seconds * sample_rate).max(1.0) as usize + 8;
        Self {
            samples: vec![[0.0; N]; needed.next_power_of_two()],
            newest: 0,
            filled: 0,
        }
    }

    /// Forgets everything, at no cost.
    pub fn clear(&mut self) {
        self.filled = 0;
    }

    /// Adds a sample.
    #[inline]
    pub fn push(&mut self, sample: [f32; N]) {
        let mask = self.samples.len() - 1;
        self.newest = (self.newest + 1) & mask;
        if let Some(place) = self.samples.get_mut(self.newest) {
            *place = sample;
        }
        self.filled = (self.filled + 1).min(self.samples.len());
    }

    #[inline]
    fn at(&self, age: usize, channel: usize) -> f32 {
        if age >= self.filled {
            return 0.0;
        }
        let mask = self.samples.len() - 1;
        let place = self.newest.wrapping_sub(age) & mask;
        self.samples.get(place).map_or(0.0, |s| s[channel])
    }

    /// The sample of a channel from `delay` samples ago, at least 1 (0 is the newest one),
    /// with a cubic curve between samples.
    #[inline]
    pub fn read(&self, delay: f32, channel: usize) -> f32 {
        let delay = delay.clamp(1.0, (self.samples.len() - 4) as f32);
        let whole = delay as usize;
        let t = delay - whole as f32;
        let [a, b, c, d] = [whole - 1, whole, whole + 1, whole + 2].map(|i| self.at(i, channel));
        let slope_b = 0.5 * (c - a);
        let slope_c = 0.5 * (d - b);
        let rise = c - b;
        let cubic = slope_b + slope_c - 2.0 * rise;
        let square = 3.0 * rise - 2.0 * slope_b - slope_c;
        ((cubic * t + square) * t + slope_b) * t + b
    }
}

/// What a [`Filter`] does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilterShape {
    /// Cutoff as the filter needs it.
    g: f32,
    /// Damping.
    k: f32,
    /// How much of its input, band and low outputs is heard.
    mix: [f32; 3],
}

/// Quality of a filter without a peak.
pub const FLAT: f32 = std::f32::consts::FRAC_1_SQRT_2;

fn cutoff(hz: f32, sample_rate: f32) -> f32 {
    (PI * (hz / sample_rate).clamp(1.0e-5, 0.47)).tan()
}

impl FilterShape {
    /// Lets low tones pass.
    pub fn low_pass(hz: f32, quality: f32, sample_rate: f32) -> Self {
        Self {
            g: cutoff(hz, sample_rate),
            k: 1.0 / quality,
            mix: [0.0, 0.0, 1.0],
        }
    }

    /// Lets high tones pass.
    pub fn high_pass(hz: f32, quality: f32, sample_rate: f32) -> Self {
        let k = 1.0 / quality;
        Self {
            g: cutoff(hz, sample_rate),
            k,
            mix: [1.0, -k, -1.0],
        }
    }

    /// Changes only phases.
    pub fn all_pass(hz: f32, quality: f32, sample_rate: f32) -> Self {
        let k = 1.0 / quality;
        Self {
            g: cutoff(hz, sample_rate),
            k,
            mix: [1.0, -2.0 * k, 0.0],
        }
    }

    /// Raises or lowers the tones around `hz` by `gain` (linear).
    pub fn bell(hz: f32, quality: f32, gain: f32, sample_rate: f32) -> Self {
        let a = gain.max(1.0e-3).sqrt();
        let k = 1.0 / (quality * a);
        Self {
            g: cutoff(hz, sample_rate),
            k,
            mix: [1.0, k * (a * a - 1.0), 0.0],
        }
    }

    /// Raises or lowers the tones below `hz`.
    pub fn low_shelf(hz: f32, quality: f32, gain: f32, sample_rate: f32) -> Self {
        let a = gain.max(1.0e-3).sqrt();
        let k = 1.0 / quality;
        Self {
            g: cutoff(hz, sample_rate) / a.sqrt(),
            k,
            mix: [1.0, k * (a - 1.0), a * a - 1.0],
        }
    }

    /// Raises or lowers the tones above `hz`.
    pub fn high_shelf(hz: f32, quality: f32, gain: f32, sample_rate: f32) -> Self {
        let a = gain.max(1.0e-3).sqrt();
        let k = 1.0 / quality;
        Self {
            g: cutoff(hz, sample_rate) * a.sqrt(),
            k,
            mix: [a * a, k * (1.0 - a) * a, 1.0 - a * a],
        }
    }
}

/// A stereo filter that stays stable however its shape moves (state variables, trapezoidal
/// integration; after A. Simper).
#[derive(Debug, Clone, Copy, Default)]
pub struct Filter {
    g: Glide,
    k: Glide,
    mix: [Glide; 3],
    state: [Frame; 2],
}

impl Filter {
    /// Moves towards `shape` during the next block.
    pub fn follow(&mut self, shape: &FilterShape, time: &Time) {
        self.g.follow(shape.g, time);
        self.k.follow(shape.k, time);
        for (glide, target) in self.mix.iter_mut().zip(shape.mix) {
            glide.follow(target, time);
        }
    }

    /// Forgets its input.
    pub fn clear(&mut self) {
        self.state = Default::default();
    }

    /// Filters one sample.
    #[inline]
    pub fn run(&mut self, input: Frame) -> Frame {
        let (g, k) = (self.g.next(), self.k.next());
        let [m0, m1, m2] = self.mix.each_mut().map(Glide::next);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let [s1, s2] = &mut self.state;
        let mut out = input;
        for ((x, s1), s2) in out.iter_mut().zip(s1).zip(s2) {
            let v3 = *x - *s2;
            let v1 = a1 * *s1 + a2 * v3;
            let v2 = *s2 + a2 * *s1 + a3 * v3;
            *s1 = 2.0 * v1 - *s1;
            *s2 = 2.0 * v2 - *s2;
            *x = m0 * *x + m1 * v1 + m2 * v2;
        }
        out
    }
}

/// Splits a sound into two or three bands that together are as loud as before.
#[derive(Debug, Clone, Copy, Default)]
pub struct Splitter {
    /// Twice each, for steep slopes.
    low: [Filter; 2],
    high: [Filter; 2],
    /// Turns the low band as the second crossover turns the others.
    turn: Filter,
    middle: [Filter; 2],
    top: [Filter; 2],
}

impl Splitter {
    /// Moves towards bands that meet at these frequencies, in Hertz.
    pub fn follow(&mut self, [first, second]: [f32; 2], time: &Time) {
        let rate = time.sample_rate;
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

    /// The bands below and above the first frequency.
    #[inline]
    pub fn two(&mut self, x: Frame) -> [Frame; 2] {
        [twice(&mut self.low, x), twice(&mut self.high, x)]
    }

    /// All three bands.
    #[inline]
    pub fn three(&mut self, x: Frame) -> [Frame; 3] {
        let [low, high] = self.two(x);
        [
            self.turn.run(low),
            twice(&mut self.middle, high),
            twice(&mut self.top, high),
        ]
    }
}

#[inline]
fn twice(filters: &mut [Filter; 2], x: Frame) -> Frame {
    let [a, b] = filters;
    b.run(a.run(x))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIME: Time = Time {
        len: 32,
        sample_rate: 48_000.0,
        tempo: 120.0,
        coefficient: 1.0,
    };

    /// Loudness of a tone after the filter, in decibels.
    fn gain(shape: FilterShape, hz: f32) -> f32 {
        let mut filter = Filter::default();
        let (mut before, mut after) = (0.0, 0.0);
        filter.follow(&shape, &TIME);
        for i in 0..48_000 {
            let x = sine((i as f32 * hz / 48_000.0).fract());
            let y = filter.run([x, x])[1];
            if i > 24_000 {
                before += x * x;
                after += y * y;
            }
        }
        10.0 * (after / before).log10()
    }

    #[test]
    fn filters_raise_and_lower_what_they_should() {
        let rate = 48_000.0;
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.3, "{a} dB instead of {b}");
        let low = FilterShape::low_pass(1_000.0, FLAT, rate);
        near(gain(low, 50.0), 0.0);
        near(gain(low, 1_000.0), -3.0);
        near(gain(low, 4_000.0), -24.4);
        near(
            gain(FilterShape::high_pass(1_000.0, FLAT, rate), 250.0),
            -24.1,
        );
        near(gain(FilterShape::all_pass(1_000.0, FLAT, rate), 900.0), 0.0);
        let bell = FilterShape::bell(1_000.0, 1.0, 4.0, rate);
        near(gain(bell, 1_000.0), 12.0);
        near(gain(bell, 30.0), 0.0);
        let shelf = FilterShape::low_shelf(500.0, FLAT, 0.25, rate);
        near(gain(shelf, 30.0), -12.0);
        near(gain(shelf, 10_000.0), 0.0);
        let shelf = FilterShape::high_shelf(2_000.0, FLAT, 4.0, rate);
        near(gain(shelf, 50.0), 0.0);
        near(gain(shelf, 18_000.0), 12.0);
    }

    #[test]
    fn a_delay_line_returns_old_samples_and_forgets_on_demand() {
        let mut line = DelayLine::<1>::new(0.001, 48_000.0);
        for i in 1..=200 {
            line.push([i as f32]);
        }
        assert_eq!(line.read(10.0, 0), 190.0);
        assert!((line.read(10.5, 0) - 189.5).abs() < 1.0e-4);
        // Longer than its room: the oldest it has.
        assert!(line.read(1.0e9, 0) > 130.0);
        line.clear();
        assert_eq!(line.read(10.0, 0), 0.0);
    }
}
