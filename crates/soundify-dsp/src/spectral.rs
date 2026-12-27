//! Plays the tones of a recording: at any speed, also standing still, and bent away from
//! their places. Every tone is a sine of its own, so nothing can fold back.

use crate::oscillator::{StereoBlock, MAX_UNISON};
use crate::partials::{Picture, PARTIALS};
use crate::sample::Sample;
use crate::sampler::{SampleBlock, Voices};
use crate::CONTROL_BLOCK;

/// Sines per tone. With more unison voices than that, the tones share them.
const COPIES: usize = 2;
/// Computed together.
const LANES: usize = 8;
/// How fast tones follow the recording, and how fast one makes room for another.
const FOLLOW_SECONDS: f32 = 0.003;
const LEAVE_SECONDS: f32 = 0.001;
/// Longest time that SMEAR lets tones hang on.
const SMEAR_SECONDS: f32 = 4.0;
/// A tone further away than this, in octaves, is another one.
const SAME: f32 = 0.06;
/// Tones softer than this have ended.
const SILENT: f32 = 1.0e-7;
/// Tones fade out below half the sample rate, in cycles per sample.
const HIGHEST: f32 = 0.49;

type Row = [f32; PARTIALS];

/// The state of the tones in one oscillator of one note.
#[derive(Debug, Clone, Copy)]
pub struct Spectral {
    /// The start of the note was not rendered yet.
    fresh: bool,
    /// Chosen when the note began.
    loop_mode: usize,
    /// In samples of the recording.
    place: f64,
    /// Where START was in the block before.
    start: f64,
    backwards: bool,
    over: bool,
    seed: u32,
    /// Octaves above 1 Hz, as in the recording.
    pitch: Row,
    left: Row,
    right: Row,
    /// In cycles, from 0 to 1.
    phases: [Row; COPIES],
    /// Levels at the end of the block before, by copy and side.
    gains: [[Row; 2]; COPIES],
}

impl Default for Spectral {
    fn default() -> Self {
        Self {
            fresh: false,
            loop_mode: 0,
            place: 0.0,
            start: 0.0,
            backwards: false,
            over: false,
            seed: 0,
            pitch: [0.0; PARTIALS],
            left: [0.0; PARTIALS],
            right: [0.0; PARTIALS],
            phases: [[0.0; PARTIALS]; COPIES],
            gains: [[[0.0; PARTIALS]; 2]; COPIES],
        }
    }
}

impl Spectral {
    /// Gets ready for a note.
    pub fn start(&mut self, seed: u32) {
        *self = Self {
            fresh: true,
            seed,
            ..Self::default()
        };
    }

    /// Adds `len` samples. `note` is the pitch in cycles per sample.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        sample: &Sample,
        block: &SampleBlock,
        voices: &Voices,
        note: f32,
        sample_rate: f32,
        len: usize,
        out: &mut StereoBlock,
    ) {
        let s = block.settings();
        let seconds = len as f32 / sample_rate.max(1.0);
        let fresh = std::mem::take(&mut self.fresh);
        // In the middle of a note the sound before was just faded out: fade in.
        let from_silence = fresh && voices.from.iter().any(|g| *g != [0.0; 2]);
        self.advance(sample, block, seconds, fresh);
        let partials = sample.partials();
        let Some((before, after, part)) = partials.at(self.place) else {
            return;
        };
        let part = if part.is_finite() { part } else { 0.0 };
        let coefficient = |time: f32| {
            if fresh {
                1.0
            } else {
                1.0 - (-seconds / time).exp()
            }
        };
        let towards = Towards {
            follow: coefficient(FOLLOW_SECONDS + SMEAR_SECONDS * s.smear.clamp(0.0, 1.0).powi(3)),
            leave: coefficient(LEAVE_SECONDS),
            // Seconds until the picture `after` is reached, for the phases of new tones.
            ahead: if s.scan.abs() < 0.01 {
                0.0
            } else {
                (1.0 - part) * partials.hop() / (sample.rate() * s.scan.abs())
            },
            clean: if s.clean <= 0.0 {
                0.0
            } else {
                1.0e-3 * 1_000.0_f32.powf(s.clean.min(1.0))
            },
        };
        self.take(
            before,
            after,
            part,
            &towards,
            note * sample_rate / root(s.root),
        );

        // The places of the tones against the played note, bent.
        let root = root(s.root).log2();
        let power = s.stretch.clamp(-1.0, 1.0).exp2();
        let mut tones: Row = [0.0; PARTIALS];
        for (tone, pitch) in tones.iter_mut().zip(&self.pitch) {
            *tone = (exp2((pitch - root) * power) + s.shift).abs() * note;
        }
        let share = Share::new(voices);
        let mut sums = [[[0.0_f32; LANES]; CONTROL_BLOCK]; 2];
        for copy in 0..COPIES {
            let mut steps: Row = [0.0; PARTIALS];
            let mut to = [[0.0; PARTIALS]; 2];
            for (p, step) in steps.iter_mut().enumerate() {
                let (ratio, gains) = share.voice(voices, copy, p);
                let pitch = tones[p] * ratio;
                *step = pitch.min(HIGHEST);
                let audible = ((HIGHEST - pitch) * 25.0).clamp(0.0, 1.0);
                to[0][p] = self.left[p] * gains[0] * audible;
                to[1][p] = self.right[p] * gains[1] * audible;
            }
            if from_silence {
                self.gains[copy] = to;
            }
            let from = std::mem::replace(&mut self.gains[copy], to);
            add(&mut self.phases[copy], &steps, &from, &to, len, &mut sums);
        }
        for (out, sums) in out.iter_mut().zip(&sums) {
            for (x, lanes) in out.iter_mut().zip(sums).take(len) {
                *x += lanes.iter().sum::<f32>();
            }
        }
    }

    /// Moves on through the recording.
    fn advance(&mut self, sample: &Sample, block: &SampleBlock, seconds: f32, fresh: bool) {
        let s = block.settings();
        let b = block.bounds(sample);
        if fresh {
            self.loop_mode = s.loop_mode;
            // From the end that lies behind it.
            let backwards = (s.loop_mode == 3) != (s.scan < 0.0);
            self.place = if backwards { b.end } else { b.start };
            self.start = b.start;
            return;
        }
        // START can be moved under a playing note, also while the time stands still.
        self.place += b.start - self.start;
        self.start = b.start;
        let step = f64::from(s.scan * sample.rate() * seconds);
        let backwards = self.backwards != (self.loop_mode == 3);
        let step = if backwards { -step } else { step };
        self.place += step;
        let (low, high) = (b.loop_start, b.end);
        let length = (high - low).max(1.0);
        match self.loop_mode {
            1 if step > 0.0 && self.place >= high => {
                self.place = low + (self.place - high).rem_euclid(length);
            }
            1 if step < 0.0 && self.place < low => {
                self.place = high - (low - self.place).rem_euclid(length);
            }
            2 if (step > 0.0 && self.place >= high) || (step < 0.0 && self.place < low) => {
                self.backwards = !self.backwards;
            }
            0 | 3 => {
                self.over |= step > 0.0 && self.place >= high;
                self.over |= step < 0.0 && self.place <= b.start.min(high);
            }
            _ => {}
        }
        self.place = self.place.clamp(0.0, sample.len() as f64);
    }

    /// Lets the tones follow the recording.
    fn take(&mut self, a: &Picture, b: &Picture, part: f32, to: &Towards, transposed: f32) {
        let mix = |a: f32, b: f32| a + (b - a) * part;
        let limit = to.clean * mix(a.peak, b.peak);
        for p in 0..PARTIALS {
            let (before, after) = (a.sounds(p), b.sounds(p));
            let pitch = match (before, after) {
                (true, true) => mix(a.pitch[p], b.pitch[p]),
                (true, false) => a.pitch[p],
                (false, true) => b.pitch[p],
                (false, false) => self.pitch[p],
            };
            let mut sides = [mix(a.left[p], b.left[p]), mix(a.right[p], b.right[p])];
            if limit > 0.0 {
                let clear = (2.0 * (sides[0] + sides[1]) / limit - 1.0).clamp(0.0, 1.0);
                sides = sides.map(|s| s * clear);
            }
            if self.over {
                sides = [0.0; 2];
            }
            let mut speed = to.follow;
            if self.left[p] + self.right[p] <= SILENT {
                if sides == [0.0; 2] {
                    (self.left[p], self.right[p]) = (0.0, 0.0);
                    continue;
                }
                self.pitch[p] = pitch;
                // As in the recording, so that attacks stay sharp.
                let (phase, ahead) = if after {
                    (b.phase[p], to.ahead)
                } else {
                    (a.phase[p], 0.0)
                };
                let phase = phase - exp2(pitch) * transposed * ahead;
                self.phases[0][p] = phase - phase.floor();
                // Its copy has another one, or both would begin as a single loud voice.
                let other = (p as u32 + 1).wrapping_mul(0x9E37_79B9) ^ self.seed;
                self.phases[1][p] = (other >> 8) as f32 / 16_777_216.0;
            } else if (pitch - self.pitch[p]).abs() > SAME {
                // Another tone took the place: this one has to leave first.
                sides = [0.0; 2];
                speed = to.leave;
            } else {
                self.pitch[p] = pitch;
            }
            self.left[p] += (sides[0] - self.left[p]) * speed;
            self.right[p] += (sides[1] - self.right[p]) * speed;
        }
    }
}

/// How the tones go to where they should be during one block.
struct Towards {
    follow: f32,
    leave: f32,
    ahead: f32,
    clean: f32,
}

fn root(key: f32) -> f32 {
    440.0 * ((key - 69.0) / 12.0).exp2()
}

/// Which unison voices play a tone: one in the middle and one of the others. All voices
/// together stay as loud as if each of them played every tone.
struct Share {
    count: usize,
    /// Voices in the middle, one or two.
    middle: usize,
}

impl Share {
    fn new(voices: &Voices) -> Self {
        let count = voices.count.clamp(1, MAX_UNISON);
        Self {
            count,
            middle: 2 - count % 2,
        }
    }

    #[inline]
    fn voice(&self, voices: &Voices, copy: usize, partial: usize) -> (f32, [f32; 2]) {
        let first = (self.count - 1) / 2;
        let (voice, share) = match (copy, self.count) {
            (0, 1 | 2) => (0, 1.0),
            (_, 1) => return (1.0, [0.0; 2]),
            (_, 2) => (1, 1.0),
            (0, _) => (first + partial % self.middle, (self.middle as f32).sqrt()),
            _ => {
                let others = self.count - self.middle;
                let other = partial % others;
                let voice = if other < first {
                    other
                } else {
                    other + self.middle
                };
                (voice, (others as f32).sqrt())
            }
        };
        let voice = voice % MAX_UNISON;
        (voices.ratios[voice], voices.to[voice].map(|g| g * share))
    }
}

/// Adds sines whose levels go from `from` to `to`.
fn add(
    phases: &mut Row,
    steps: &Row,
    from: &[Row; 2],
    to: &[Row; 2],
    len: usize,
    sums: &mut [[[f32; LANES]; CONTROL_BLOCK]; 2],
) {
    let len = len.min(CONTROL_BLOCK);
    let per_sample = 1.0 / len.max(1) as f32;
    let [left, right] = sums;
    for (group, phases) in phases.chunks_exact_mut(LANES).enumerate() {
        let lanes = |row: &Row| -> [f32; LANES] {
            std::array::from_fn(|i| row[(group * LANES + i) % PARTIALS])
        };
        let mut levels = [lanes(&from[0]), lanes(&from[1])];
        let ends = [lanes(&to[0]), lanes(&to[1])];
        if levels == [[0.0; LANES]; 2] && ends == levels {
            continue;
        }
        let ramps: [[f32; LANES]; 2] = std::array::from_fn(|side| {
            std::array::from_fn(|i| (ends[side][i] - levels[side][i]) * per_sample)
        });
        let steps = lanes(steps);
        let mut sin: [f32; LANES] = std::array::from_fn(|i| sine(phases[i]));
        let mut cos: [f32; LANES] = std::array::from_fn(|i| sine(phases[i] + 0.25));
        let turn_sin: [f32; LANES] = std::array::from_fn(|i| sine(steps[i]));
        let turn_cos: [f32; LANES] = std::array::from_fn(|i| sine(steps[i] + 0.25));
        for (left, right) in left.iter_mut().zip(right.iter_mut()).take(len) {
            for i in 0..LANES {
                left[i] += sin[i] * levels[0][i];
                right[i] += sin[i] * levels[1][i];
                levels[0][i] += ramps[0][i];
                levels[1][i] += ramps[1][i];
                let next = sin[i] * turn_cos[i] + cos[i] * turn_sin[i];
                cos[i] = cos[i] * turn_cos[i] - sin[i] * turn_sin[i];
                sin[i] = next;
            }
        }
        for (phase, step) in phases.iter_mut().zip(&steps) {
            let next = *phase + step * len as f32;
            *phase = next - next as i32 as f32;
        }
    }
}

/// The sine of a phase in cycles, from 0 to 2. Exact to 4 millionths.
#[inline]
fn sine(phase: f32) -> f32 {
    // To the nearest zero of the sine, half a cycle apart.
    let halves = (2.0 * phase + 0.5) as i32;
    let x = (phase - 0.5 * halves as f32) * std::f32::consts::TAU;
    let sign = 1.0 - 2.0 * (halves & 1) as f32;
    let y = x * x;
    let sum = 1.0 / 362_880.0;
    let sum = sum * y - 1.0 / 5_040.0;
    let sum = sum * y + 1.0 / 120.0;
    let sum = sum * y - 1.0 / 6.0;
    sign * x * (sum * y + 1.0)
}

/// 2 to the power of `x`, for `x` from -100 to 100. Exact to 3 millionths.
#[inline]
fn exp2(x: f32) -> f32 {
    let x = x.clamp(-100.0, 100.0);
    let whole = (x + 128.0) as i32 - 128;
    let t = (x - whole as f32) * std::f32::consts::LN_2;
    let sum = 1.0 / 5_040.0;
    let sum = sum * t + 1.0 / 720.0;
    let sum = sum * t + 1.0 / 120.0;
    let sum = sum * t + 1.0 / 24.0;
    let sum = sum * t + 1.0 / 6.0;
    let sum = sum * t + 0.5;
    let sum = (sum * t + 1.0) * t + 1.0;
    sum * f32::from_bits(((whole + 127) as u32) << 23)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_functions_are_exact_enough() {
        for i in 0..2_000 {
            let phase = i as f32 / 1_000.0;
            let exact = (f64::from(phase) * std::f64::consts::TAU).sin() as f32;
            assert!((sine(phase) - exact).abs() < 4.5e-6, "{phase}");
            let x = i as f32 / 50.0 - 20.0;
            assert!((exp2(x) / x.exp2() - 1.0).abs() < 3.0e-6, "{x}");
        }
        assert!(exp2(f32::INFINITY).is_finite());
    }

    #[test]
    fn unison_voices_together_stay_as_loud() {
        for count in 1..=MAX_UNISON {
            let mut to = [[0.0; 2]; MAX_UNISON];
            to[..count].fill([(1.0 / count as f32).sqrt(); 2]);
            let ratios = std::array::from_fn(|i| i as f32);
            let voices = Voices {
                ratios: &ratios,
                from: &to,
                to: &to,
                count,
            };
            let share = Share::new(&voices);
            let power = |p| -> f32 {
                let copies = (0..COPIES).map(|c| share.voice(&voices, c, p).1[0].powi(2));
                copies.sum()
            };
            assert!(
                (0..PARTIALS).all(|p| (power(p) - 1.0).abs() < 1.0e-5),
                "{count}"
            );
            // All of them have something to do.
            let used = |voice: usize| {
                let mut all = (0..COPIES).flat_map(|c| (0..PARTIALS).map(move |p| (c, p)));
                all.any(|(c, p)| {
                    let (ratio, gains) = share.voice(&voices, c, p);
                    ratio == voice as f32 && gains[0] > 0.0
                })
            };
            assert!((0..count).all(used), "{count}");
        }
    }
}
