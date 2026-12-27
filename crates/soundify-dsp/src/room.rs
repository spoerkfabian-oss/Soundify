//! Rooms for the convolver: what a room answers to a single clap, ready for fast computing,
//! and the built-in ones, which are calculated.

use std::f32::consts::{FRAC_1_SQRT_2, TAU};

use realfft::{RealFftPlanner, RealToComplex};

use crate::lfo::random;

/// Longest answer in seconds. What comes later is faded out.
pub const MAX_ROOM_SECONDS: f32 = 6.0;
/// Fade at the end of an answer that is cut.
const FADE_SECONDS: f32 = 0.05;

/// The start of the answer is cut into short pieces, the rest into long ones: short pieces come
/// soon, long ones are cheap.
pub(crate) const SHORT: usize = 128;
pub(crate) const LONG: usize = 2048;
/// Short pieces. They bridge the time that the long ones need: one length to collect the
/// sound, one to compute, less the delay of the short ones.
pub(crate) const SHORT_PIECES: usize = 2 * LONG / SHORT - 1;

/// Number of long pieces for the longest answer.
pub(crate) fn long_pieces(sample_rate: f32) -> usize {
    let len = (MAX_ROOM_SECONDS * sample_rate) as usize;
    len.saturating_sub(SHORT * SHORT_PIECES).div_ceil(LONG)
}

/// A part of an answer in pieces, and the same with every piece growing from 0 to all of itself.
/// Both together make every course of loudness that is straight within a piece.
#[derive(Debug, Clone)]
pub(crate) struct Part {
    pub plain: Pieces,
    pub growing: Pieces,
}

impl Part {
    fn new(answer: &[f32], size: usize) -> Self {
        let mut growing = answer.to_vec();
        for piece in growing.chunks_mut(size) {
            for (i, x) in piece.iter_mut().enumerate() {
                *x *= i as f32 / size as f32;
            }
        }
        Self {
            plain: Pieces::of(answer, size),
            growing: Pieces::of(&growing, size),
        }
    }
}

/// Spectra of pieces of equal length: all real parts of one, then its imaginary parts.
#[derive(Debug, Clone, Default)]
pub(crate) struct Pieces {
    values: Vec<f32>,
    /// Bins per spectrum.
    bins: usize,
}

impl Pieces {
    /// `count` silent ones for pieces of `size` samples.
    pub fn silent(count: usize, size: usize) -> Self {
        let bins = size + 1;
        Self {
            values: vec![0.0; 2 * bins * count],
            bins,
        }
    }

    fn of(answer: &[f32], size: usize) -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(2 * size);
        let mut all = Self::silent(answer.len().div_ceil(size), size);
        for (piece, to) in answer.chunks(size).zip(0..) {
            all.fill(to, piece, fft.as_ref());
        }
        all
    }

    fn fill(&mut self, place: usize, piece: &[f32], fft: &dyn RealToComplex<f32>) {
        let mut input = fft.make_input_vec();
        for (to, x) in input.iter_mut().zip(piece) {
            *to = *x;
        }
        let mut bins = fft.make_output_vec();
        // Only fails for wrong lengths.
        if fft.process(&mut input, &mut bins).is_ok() {
            if let Some((re, im)) = self.get_mut(place) {
                for ((re, im), bin) in re.iter_mut().zip(im).zip(&bins) {
                    (*re, *im) = (bin.re, bin.im);
                }
            }
        }
    }

    pub fn silence(&mut self) {
        self.values.fill(0.0);
    }

    pub fn count(&self) -> usize {
        self.values.len() / (2 * self.bins).max(1)
    }

    /// Real and imaginary parts of a spectrum.
    pub fn get(&self, place: usize) -> Option<(&[f32], &[f32])> {
        let first = 2 * self.bins * place;
        let both = self.values.get(first..first + 2 * self.bins)?;
        Some(both.split_at(self.bins))
    }

    pub fn get_mut(&mut self, place: usize) -> Option<(&mut [f32], &mut [f32])> {
        let first = 2 * self.bins * place;
        let both = self.values.get_mut(first..first + 2 * self.bins)?;
        Some(both.split_at_mut(self.bins))
    }
}

/// The answer of a room, ready for the convolver at one sample rate.
#[derive(Debug, Clone)]
pub struct Room {
    /// Left and right.
    pub(crate) short: [Part; 2],
    pub(crate) long: [Part; 2],
}

impl Room {
    /// Prepares an answer that was recorded with `rate` samples per second for an engine
    /// with `sample_rate`. Slow, and allocates.
    pub fn new(answer: &[[f32; 2]], rate: f32, sample_rate: f32) -> Self {
        let mut sides = [0, 1].map(|side| {
            let samples: Vec<f32> = answer.iter().map(|frame| frame[side]).collect();
            resampled(&samples, rate, sample_rate)
        });
        tidy(&mut sides, sample_rate);
        let split = SHORT * SHORT_PIECES;
        let part = |side: &Vec<f32>, long: bool| {
            let (start, rest) = side.split_at(split.min(side.len()));
            if long {
                Part::new(rest, LONG)
            } else {
                Part::new(start, SHORT)
            }
        };
        Self {
            short: sides.each_ref().map(|s| part(s, false)),
            long: sides.each_ref().map(|s| part(s, true)),
        }
    }
}

/// Removes silence at the start, limits the length and makes the answer about as loud as what
/// goes in.
fn tidy(sides: &mut [Vec<f32>; 2], sample_rate: f32) {
    let all = || sides.iter().flatten();
    let peak = all().fold(0.0_f32, |p, x| p.max(x.abs()));
    let heard = |side: &Vec<f32>| side.iter().position(|x| x.abs() > 0.01 * peak);
    let start = sides.iter().filter_map(heard).min().unwrap_or(0);
    let most = (MAX_ROOM_SECONDS * sample_rate) as usize;
    for side in sides.iter_mut() {
        side.drain(..start);
        if side.len() > most {
            side.truncate(most);
            let fade = (FADE_SECONDS * sample_rate) as usize;
            for (i, x) in side.iter_mut().rev().take(fade).enumerate() {
                *x *= i as f32 / fade as f32;
            }
        }
    }
    let energy: f32 = sides.iter().flatten().map(|x| x * x).sum::<f32>() / 2.0;
    let gain = if energy > 1.0e-12 {
        1.0 / energy.sqrt()
    } else {
        0.0
    };
    sides.iter_mut().flatten().for_each(|x| *x *= gain);
}

/// The same sound at another sample rate.
fn resampled(samples: &[f32], from: f32, to: f32) -> Vec<f32> {
    /// Samples at each side that count.
    const REACH: i64 = 24;
    let step = f64::from(from) / f64::from(to);
    if !step.is_finite() || step <= 0.0 {
        return Vec::new();
    }
    let samples = &samples[..samples.len().min((1.5 * MAX_ROOM_SECONDS * from) as usize)];
    let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
    if (step - 1.0).abs() < 1.0e-6 {
        return samples.iter().copied().map(clean).collect();
    }
    // Tones that the new rate cannot hold go.
    let limit = (1.0 / step).min(1.0);
    let reach = (REACH as f64 / limit).ceil();
    let count = (samples.len() as f64 / step) as usize;
    // The curve that every sample is spread with, finely divided.
    const FINE: f64 = 512.0;
    let curve: Vec<f32> = (0..=(reach * FINE) as usize + 1)
        .map(|i| {
            let away = i as f64 / FINE;
            let turn = std::f64::consts::PI * away * limit;
            let sinc = if i == 0 { 1.0 } else { turn.sin() / turn };
            let window = 0.5 + 0.5 * (std::f64::consts::PI * (away / reach).min(1.0)).cos();
            (limit * sinc * window) as f32
        })
        .collect();
    (0..count)
        .map(|i| {
            let middle = i as f64 * step;
            let first = (middle - reach).ceil().max(0.0) as usize;
            let last = ((middle + reach) as usize).min(samples.len().saturating_sub(1));
            let mut sum = 0.0;
            for (at, x) in samples.iter().enumerate().take(last + 1).skip(first) {
                let place = (at as f64 - middle).abs() * FINE;
                let (index, between) = (place as usize, place.fract() as f32);
                if let Some([a, b]) = curve.get(index..index + 2) {
                    sum += clean(*x) * (a + between * (b - a));
                }
            }
            sum
        })
        .collect()
}

/// Names of the built-in rooms. Saved sounds contain them: never change one.
pub const ROOM_NAMES: [&str; 10] = [
    "Small Room",
    "Studio",
    "Chamber",
    "Concert Hall",
    "Cathedral",
    "Bright Plate",
    "Spring",
    "Reverse",
    "Gated",
    "Metal Tank",
];

/// How the loudness of a built-in room goes on.
#[derive(Clone, Copy, PartialEq)]
enum Course {
    /// Dies away.
    Falls,
    /// Grows and ends.
    Rises,
    /// Stays for a while and ends.
    Stays,
    /// Runs to and fro in a spring, high tones later than low ones.
    Springs,
    /// Dies away with the tones of a metal body.
    Rings,
}

struct Plan {
    /// Until it is 60 dB softer, or its end.
    seconds: f32,
    /// Highest tones at the start and at the end, in Hertz.
    bright: (f32, f32),
    /// Lowest tones.
    low: f32,
    /// Echoes of single walls, and when the last of them comes.
    walls: (usize, f32),
    course: Course,
}

fn plan(which: usize) -> Plan {
    let plan = |seconds, bright, low, walls, course| Plan {
        seconds,
        bright,
        low,
        walls,
        course,
    };
    use Course::{Falls, Rings, Rises, Springs, Stays};
    match which {
        0 => plan(0.4, (9_000.0, 3_000.0), 120.0, (9, 0.02), Falls),
        1 => plan(0.8, (14_000.0, 6_000.0), 90.0, (12, 0.035), Falls),
        2 => plan(1.5, (12_000.0, 3_500.0), 80.0, (10, 0.05), Falls),
        3 => plan(2.6, (11_000.0, 2_500.0), 50.0, (16, 0.09), Falls),
        4 => plan(5.5, (8_000.0, 1_500.0), 40.0, (14, 0.16), Falls),
        5 => plan(2.0, (18_000.0, 9_000.0), 180.0, (0, 0.0), Falls),
        6 => plan(2.2, (5_000.0, 3_000.0), 150.0, (0, 0.0), Springs),
        7 => plan(1.6, (14_000.0, 10_000.0), 120.0, (0, 0.0), Rises),
        8 => plan(0.35, (13_000.0, 9_000.0), 100.0, (8, 0.03), Stays),
        _ => plan(3.0, (12_000.0, 4_000.0), 160.0, (6, 0.02), Rings),
    }
}

/// Calculates a built-in room; the first for unknown ones. Always gives the same.
pub fn built_in_room(which: usize, sample_rate: f32) -> Vec<[f32; 2]> {
    let plan = plan(if which < ROOM_NAMES.len() { which } else { 0 });
    let len = (plan.seconds.min(MAX_ROOM_SECONDS) * sample_rate) as usize;
    let mut out = vec![[0.0; 2]; len];
    let chance = |stream: usize, i: usize| {
        let x = random(which as u32 + 101, stream as u32, i as u32);
        x as f32 / u32::MAX as f32 * 2.0 - 1.0
    };
    for side in 0..2 {
        let samples = match plan.course {
            Course::Springs => springs(side, len, sample_rate),
            _ => (0..len).map(|i| chance(side, i)).collect(),
        };
        let (mut high, mut low) = ([0.0_f32; 2], 0.0_f32);
        let low_step = 1.0 - (-TAU * plan.low / sample_rate).exp();
        for (i, (x, frame)) in samples.into_iter().zip(&mut out).enumerate() {
            let way = i as f32 / len as f32;
            // The air takes the high tones first.
            let hz = plan.bright.0 * (plan.bright.1 / plan.bright.0).powf(way);
            let step = 1.0 - (-TAU * hz / sample_rate).exp();
            let mut x = x;
            for state in &mut high {
                *state += step * (x - *state);
                x = *state;
            }
            low += low_step * (x - low);
            let fall = 10.0_f32.powf(-3.0 * way);
            // Grows within the first moments instead of beginning with a crack.
            let begin = 1.0 - (-(i as f32) / (0.004 * sample_rate)).exp();
            // So that it does not break off.
            let end = ((1.0 - way) * len as f32 / (0.01 * sample_rate)).min(1.0);
            let loudness = match plan.course {
                Course::Falls | Course::Rings => fall * begin,
                Course::Springs => fall,
                Course::Rises => 10.0_f32.powf(-3.0 * (1.0 - way)),
                Course::Stays => begin * (1.0 - 0.4 * way),
            };
            frame[side] = loudness * end * (x - low);
        }
        if plan.course == Course::Rings {
            for (number, hz) in [317.0, 541.0, 907.0, 1_423.0, 2_311.0, 3_719.0]
                .into_iter()
                .enumerate()
            {
                let hz = hz * (1.0 + 0.004 * side as f32);
                let start = chance(7 + side, number);
                for (i, frame) in out.iter_mut().enumerate() {
                    let seconds = i as f32 / sample_rate;
                    let fall = (-seconds * (2.0 + 0.6 * number as f32)).exp();
                    let turn = (hz * seconds + start).rem_euclid(1.0);
                    frame[side] += 0.05 * fall * (TAU * turn).sin();
                }
            }
        }
        let (count, last) = plan.walls;
        for wall in 0..count {
            let way = (wall as f32 + 0.5 + 0.45 * chance(3 + side, wall)) / count as f32;
            let at = (way * last * sample_rate) as usize;
            let sign = if chance(5, wall) < 0.0 { -1.0 } else { 1.0 };
            // A wall swallows high tones, so its echo is a little wider than one sample.
            for (i, share) in [0.25, 0.5, 0.25].into_iter().enumerate() {
                if let Some(frame) = out.get_mut(at + i) {
                    frame[side] += 2.0 * share * sign * (1.0 - 0.7 * way);
                }
            }
        }
    }
    out
}

/// A clap that runs to and fro in two springs and is drawn out more every time.
fn springs(side: usize, len: usize, sample_rate: f32) -> Vec<f32> {
    let mut out = vec![0.0; len];
    for (spring, seconds) in [0.037, 0.045].into_iter().enumerate() {
        let seconds = seconds * (1.0 + 0.03 * side as f32);
        let mut round = 1;
        while (seconds * round as f32 * sample_rate) as usize + 1 < len {
            // High tones up to 4 kHz arrive first, low ones later: a falling chirp.
            let start = (seconds * round as f32 * sample_rate) as usize;
            let chirp = 0.012 * round as f32;
            let count = (chirp * sample_rate) as usize;
            let sign = if (round + spring) % 2 == 0 { 1.0 } else { -1.0 };
            let mut turn = 0.0_f32;
            for (i, x) in out.iter_mut().skip(start).take(count).enumerate() {
                let way = i as f32 / count as f32;
                turn = (turn + 4_000.0 * (0.04_f32).powf(way) / sample_rate).fract();
                let window = (std::f32::consts::PI * way).sin();
                *x += sign * window * FRAC_1_SQRT_2 * (TAU * turn).sin() / (round as f32).sqrt();
            }
            round += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_rooms_are_clean_and_as_loud_as_each_other() {
        for (which, name) in ROOM_NAMES.iter().enumerate() {
            let mut sides = [vec![], vec![]];
            for frame in built_in_room(which, 48_000.0) {
                for (side, x) in sides.iter_mut().zip(frame) {
                    assert!(x.is_finite() && x.abs() < 5.0, "{name}: {x}");
                    side.push(x);
                }
            }
            let energy = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>();
            let balance = energy(&sides[0]) / energy(&sides[1]);
            assert!((0.7..1.4).contains(&balance), "{name}: {balance}");
            let both: f32 = sides[0].iter().zip(&sides[1]).map(|(l, r)| l * r).sum();
            let common = both / (energy(&sides[0]) * energy(&sides[1])).sqrt();
            assert!(common.abs() < 0.6, "{name}: {common}");
            tidy(&mut sides, 48_000.0);
            let loud = energy(&sides[0]) + energy(&sides[1]);
            assert!((loud - 2.0).abs() < 0.01, "{name}: {loud}");
        }
    }

    #[test]
    fn another_sample_rate_keeps_pitch_and_level() {
        let tone = |rate: f32| -> Vec<f32> {
            let count = (0.2 * rate) as usize;
            (0..count)
                .map(|i| (TAU * (1_000.0 * i as f32 / rate).fract()).sin())
                .collect()
        };
        for (from, to) in [(44_100.0, 48_000.0), (96_000.0, 44_100.0)] {
            let (new, wanted) = (resampled(&tone(from), from, to), tone(to));
            for i in 1_000..wanted.len() - 1_000 {
                assert!((new[i] - wanted[i]).abs() < 0.01, "{from} to {to} at {i}");
            }
        }
        assert!(resampled(&[f32::NAN; 9], 0.0, 48_000.0).is_empty());
        let clean = resampled(&[f32::NAN; 99], 44_100.0, 48_000.0);
        assert!(clean.iter().all(|x| *x == 0.0));
    }

    #[test]
    fn empty_and_too_long_answers_are_taken() {
        let empty = Room::new(&[], 48_000.0, 48_000.0);
        assert_eq!(
            empty.short[0].plain.count() + empty.long[0].plain.count(),
            0
        );
        let long = Room::new(&vec![[0.5; 2]; 480_000], 48_000.0, 48_000.0);
        assert_eq!(long.short[1].plain.count(), SHORT_PIECES);
        assert_eq!(long.long[1].growing.count(), long_pieces(48_000.0));
    }
}
