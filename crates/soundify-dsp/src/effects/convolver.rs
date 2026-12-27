//! Convolver: puts the sound into a recorded or calculated room.
//!
//! Every sample starts the whole answer of the room, which is far too much to add up one by
//! one. In spectra it is one multiplication per tone (partitioned convolution; W. G. Gardner,
//! 1995). The first part of the answer is computed in short pieces, so that the room starts
//! after 128 samples; the rest in long pieces, whose work is spread evenly over the time
//! until they are heard.

use std::sync::Arc;

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use super::parts::{blend, DelayLine, Filter, FilterShape, Glide, Time, FLAT};
use super::{Effect, EffectSettings};
use crate::oscillator::StereoBlock;
use crate::room::{long_pieces, Pieces, Room, LONG, SHORT, SHORT_PIECES};

/// Longest wait before the room, in seconds.
const LONGEST_WAIT: f32 = 0.25;
/// Steps of the work on a long piece: one per short piece.
const STEPS: usize = LONG / SHORT;
/// The first two steps look at the input, the last two make the output.
const SUMS: usize = STEPS - 4;
/// How much faster the room dies away if the length knob is at zero, in powers of e per
/// second.
const SHORTEST: f32 = 40.0;

/// Settings of the convolver.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConvolverSettings {
    /// 1 is the whole answer of the room; less lets it die away faster.
    pub length: f32,
    /// Wait before the room, in seconds.
    pub wait: f32,
    /// Tones below this many Hertz get no room.
    pub low_cut: f32,
    /// Neither do those above.
    pub high_cut: f32,
    /// 0 is mono, 1 full stereo.
    pub width: f32,
    /// Share of the room, 0 to 1.
    pub mix: f32,
}

/// The transforms for pieces of one length, with their working memory.
#[derive(Clone)]
struct Transform {
    forward: Arc<dyn RealToComplex<f32>>,
    back: Arc<dyn ComplexToReal<f32>>,
    samples: Vec<f32>,
    bins: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl std::fmt::Debug for Transform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Transform").finish_non_exhaustive()
    }
}

impl Transform {
    fn new(size: usize) -> Self {
        let mut planner = RealFftPlanner::new();
        let forward = planner.plan_fft_forward(2 * size);
        let back = planner.plan_fft_inverse(2 * size);
        let scratch = forward.get_scratch_len().max(back.get_scratch_len());
        Self {
            samples: forward.make_input_vec(),
            bins: forward.make_output_vec(),
            scratch: vec![Complex32::default(); scratch],
            forward,
            back,
        }
    }

    /// Spectrum of `input`, two pieces long. `fall` lets the room die away faster, in powers of
    /// e per sample: earlier input counts less, and `sound` takes back what is too much.
    fn look(&mut self, input: &[f32], fall: f32, (re, im): (&mut [f32], &mut [f32])) {
        let step = (-fall).exp();
        let mut weight = 1.0;
        for (to, x) in self.samples.iter_mut().zip(input).rev() {
            *to = weight * *x;
            weight *= step;
        }
        let len = self.forward.get_scratch_len();
        let Some(scratch) = self.scratch.get_mut(..len) else {
            return;
        };
        let (samples, bins) = (&mut self.samples, &mut self.bins);
        // Only fails for wrong lengths.
        if self
            .forward
            .process_with_scratch(samples, bins, scratch)
            .is_ok()
        {
            for ((re, im), bin) in re.iter_mut().zip(im).zip(bins) {
                (*re, *im) = (bin.re, bin.im);
            }
        }
    }

    /// The sound of a spectrum. Its first half is wrong by nature; `out` gets the second.
    fn sound(&mut self, re: &[f32], im: &[f32], fall: f32, out: &mut [f32]) {
        for ((bin, re), im) in self.bins.iter_mut().zip(re).zip(im) {
            *bin = Complex32::new(*re, *im);
        }
        // Both ends have no phase; rounding may have left some, which the transform refuses.
        if let [first, .., last] = self.bins.as_mut_slice() {
            (first.im, last.im) = (0.0, 0.0);
        }
        let len = self.back.get_scratch_len();
        let Some(scratch) = self.scratch.get_mut(..len) else {
            return;
        };
        let (samples, bins) = (&mut self.samples, &mut self.bins);
        let done = self.back.process_with_scratch(bins, samples, scratch);
        let gain = 1.0 / samples.len() as f32;
        let half = samples.len() / 2;
        let step = (-fall).exp();
        let mut weight = (fall * (half as f32 - 1.0)).exp();
        for (to, x) in out.iter_mut().zip(samples.iter().skip(half)) {
            *to = if done.is_ok() { weight * gain * x } else { 0.0 };
            weight *= step;
        }
    }
}

/// Spectra of the last pieces of the input, and the sum with the answer.
#[derive(Debug, Clone)]
struct Memory {
    pieces: [Pieces; 2],
    /// Place of the newest one.
    newest: usize,
    /// How many are not from before the last silence.
    filled: usize,
    sums: [Pieces; 2],
}

impl Memory {
    fn new(count: usize, size: usize) -> Self {
        let count = count.max(1);
        Self {
            pieces: std::array::from_fn(|_| Pieces::silent(count, size)),
            newest: 0,
            filled: 0,
            sums: std::array::from_fn(|_| Pieces::silent(1, size)),
        }
    }

    /// Makes room for a new piece.
    fn turn(&mut self) {
        let count = self.pieces[0].count();
        self.newest = (self.newest + 1) % count;
        self.filled = (self.filled + 1).min(count);
        for sum in &mut self.sums {
            if let Some((re, im)) = sum.get_mut(0) {
                re.fill(0.0);
                im.fill(0.0);
            }
        }
    }

    /// Adds the pieces `from..to` of the answer, each multiplied by its gain.
    fn add(&mut self, room: &[Pieces; 2], from: usize, to: usize, gain: impl Fn(usize) -> f32) {
        let count = self.pieces[0].count();
        for age in from..to.min(self.filled) {
            let place = (self.newest + count - age) % count;
            let gain = gain(age);
            let sides = self.pieces.iter().zip(room).zip(&mut self.sums);
            for ((input, answer), sum) in sides {
                let (Some(x), Some(h), Some(sum)) =
                    (input.get(place), answer.get(age), sum.get_mut(0))
                else {
                    continue;
                };
                let x = x.0.iter().zip(x.1);
                let h = h.0.iter().zip(h.1);
                for (((re, im), (xr, xi)), (hr, hi)) in sum.0.iter_mut().zip(sum.1).zip(x).zip(h) {
                    *re += gain * (xr * hr - xi * hi);
                    *im += gain * (xr * hi + xi * hr);
                }
            }
        }
    }
}

/// The effect.
#[derive(Debug, Clone)]
pub struct Convolver {
    /// The room in use, and the one to use once the sound of it has faded out. Somebody else
    /// keeps both too, so that nothing is freed here.
    room: Option<Arc<Room>>,
    wanted: Option<Arc<Room>>,
    /// Samples that stay silent after a change, until nothing of the old room is left.
    settling: usize,
    short: Transform,
    long: Transform,
    recent: Memory,
    earlier: Memory,
    /// The last two long pieces of the input, as a ring.
    input: [Vec<f32>; 2],
    /// Place of the next sample in it.
    next: usize,
    /// The long piece that is being worked on, in order.
    frame: [Vec<f32>; 2],
    soon: [[f32; SHORT]; 2],
    /// What the long pieces give now, and what is being made.
    later: [Vec<f32>; 2],
    coming: [Vec<f32>; 2],
    /// Powers of e per sample that the room dies away faster, and the same for the long piece
    /// that is being worked on.
    fall: f32,
    long_fall: f32,
    waiting: DelayLine<2>,
    wait: Glide,
    low_cut: Filter,
    high_cut: Filter,
    width: Glide,
    mix: Glide,
}

impl Convolver {
    pub fn new(sample_rate: f32) -> Self {
        let long = || std::array::from_fn(|_| vec![0.0; LONG]);
        let double = || std::array::from_fn(|_| vec![0.0; 2 * LONG]);
        Self {
            room: None,
            wanted: None,
            settling: 0,
            short: Transform::new(SHORT),
            long: Transform::new(LONG),
            recent: Memory::new(SHORT_PIECES, SHORT),
            earlier: Memory::new(long_pieces(sample_rate), LONG),
            input: double(),
            next: 0,
            frame: double(),
            soon: [[0.0; SHORT]; 2],
            later: long(),
            coming: long(),
            fall: 0.0,
            long_fall: 0.0,
            waiting: DelayLine::new(LONGEST_WAIT, sample_rate),
            wait: Glide::default(),
            low_cut: Filter::default(),
            high_cut: Filter::default(),
            width: Glide::default(),
            mix: Glide::default(),
        }
    }

    /// Chooses the room. The caller keeps it as long as this may hold it.
    pub fn set_room(&mut self, room: &Option<Arc<Room>>) {
        let same = match (&self.wanted, room) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.wanted.clone_from(room);
        }
    }

    fn has_wanted_room(&self) -> bool {
        self.room.as_ref().map(Arc::as_ptr) == self.wanted.as_ref().map(Arc::as_ptr)
    }

    /// A short piece of input is complete: computes what follows.
    fn step(&mut self) {
        let Some(room) = &self.room else {
            return;
        };
        // The answer gets softer from piece to piece.
        let gain = |fall: f32, samples: usize| (-fall * samples as f32).exp();
        let fall = self.fall;
        let mask = 2 * LONG - 1;

        self.recent.turn();
        for (side, input) in self.input.iter().enumerate() {
            let start = self.next.wrapping_sub(2 * SHORT);
            let last: [f32; 2 * SHORT] =
                std::array::from_fn(|i| input[start.wrapping_add(i) & mask]);
            if let Some(piece) = self.recent.pieces[side].get_mut(self.recent.newest) {
                self.short.look(&last, fall, piece);
            }
        }
        self.recent
            .add(&room.short, 0, SHORT_PIECES, |age| gain(fall, age * SHORT));
        for (sum, out) in self.recent.sums.iter().zip(&mut self.soon) {
            if let Some((re, im)) = sum.get(0) {
                self.short.sound(re, im, fall, out);
            }
        }

        let step = self.next / SHORT % STEPS;
        match step {
            0 => {
                // What was made in the last round is heard from now on.
                std::mem::swap(&mut self.later, &mut self.coming);
                self.earlier.turn();
                self.long_fall = fall;
                for (frame, input) in self.frame.iter_mut().zip(&self.input) {
                    for (i, x) in frame.iter_mut().enumerate() {
                        *x = input[(self.next + i) & mask];
                    }
                }
                self.look(0);
            }
            1 => self.look(1),
            s if s < 2 + SUMS => {
                let count = self.earlier.pieces[0].count();
                let place = |part: usize| (part * count).div_ceil(SUMS);
                let (from, to) = (place(s - 2), place(s - 1));
                let start = SHORT * SHORT_PIECES;
                let fall = self.long_fall;
                let gain = |age: usize| gain(fall, start + age * LONG);
                self.earlier.add(&room.long, from, to, gain);
            }
            s => {
                let side = s - 2 - SUMS;
                let sum = self.earlier.sums.get(side).and_then(|s| s.get(0));
                if let (Some((re, im)), Some(out)) = (sum, self.coming.get_mut(side)) {
                    self.long.sound(re, im, self.long_fall, out);
                }
            }
        }
    }

    /// Spectrum of the long piece of one side.
    fn look(&mut self, side: usize) {
        let newest = self.earlier.newest;
        if let Some(piece) = self.earlier.pieces[side].get_mut(newest) {
            self.long.look(&self.frame[side], self.long_fall, piece);
        }
    }
}

impl Effect for Convolver {
    fn process(&mut self, settings: &EffectSettings, block: &mut StereoBlock, time: &Time) {
        let s = &settings.convolver;
        let rate = time.sample_rate;
        if !self.has_wanted_room() && (time.coefficient >= 1.0 || self.mix.now() < 1.0e-3) {
            self.settling = if self.room.is_some() && time.coefficient < 1.0 {
                // What is being made, what waits and what is heard.
                3 * LONG
            } else {
                0
            };
            self.room.clone_from(&self.wanted);
        }
        let ready = self.has_wanted_room() && self.room.is_some() && self.settling == 0;
        self.settling = self.settling.saturating_sub(time.len);
        self.mix.follow(if ready { s.mix } else { 0.0 }, time);
        self.width.follow(s.width, time);
        let short = 1.0 - s.length.clamp(0.0, 1.0);
        let fall = SHORTEST * short * short / rate;
        self.fall += time.coefficient * (fall - self.fall);
        let wait = s.wait.clamp(0.0, LONGEST_WAIT) * rate;
        self.wait.follow(wait, &time.slowly(0.15));
        self.low_cut
            .follow(&FilterShape::high_pass(s.low_cut, FLAT, rate), time);
        self.high_cut
            .follow(&FilterShape::low_pass(s.high_cut, FLAT, rate), time);

        let [left, right] = block;
        for (l, r) in left.iter_mut().zip(right).take(time.len) {
            let (at, long) = (self.next % SHORT, self.next % LONG);
            let wet = [0, 1].map(|side| self.soon[side][at] + self.later[side][long]);

            self.waiting.push([*l, *r]);
            let wait = self.wait.next();
            let input = [self.waiting.read(wait, 0), self.waiting.read(wait, 1)];
            let input = self.high_cut.run(self.low_cut.run(input));
            for (ring, x) in self.input.iter_mut().zip(input) {
                if let Some(place) = ring.get_mut(self.next) {
                    *place = x;
                }
            }
            self.next = (self.next + 1) % (2 * LONG);
            if self.next.is_multiple_of(SHORT) {
                self.step();
            }

            let middle = 0.5 * (wet[0] + wet[1]);
            let (width, mix) = (self.width.next(), self.mix.next());
            *l = blend(*l, blend(middle, wet[0], width), mix);
            *r = blend(*r, blend(middle, wet[1], width), mix);
        }
    }

    fn clear(&mut self) {
        self.waiting.clear();
        self.low_cut.clear();
        self.high_cut.clear();
        self.recent.filled = 0;
        self.earlier.filled = 0;
        self.soon = [[0.0; SHORT]; 2];
        for buffer in [&mut self.input, &mut self.frame] {
            buffer.iter_mut().flatten().for_each(|x| *x = 0.0);
        }
        for buffer in [&mut self.later, &mut self.coming] {
            buffer.iter_mut().flatten().for_each(|x| *x = 0.0);
        }
        for sum in self.recent.sums.iter_mut().chain(&mut self.earlier.sums) {
            if let Some((re, im)) = sum.get_mut(0) {
                re.fill(0.0);
                im.fill(0.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lfo::random;
    use crate::CONTROL_BLOCK;

    fn chance(stream: u32, i: usize) -> f32 {
        random(9, stream, i as u32) as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    #[test]
    fn it_gives_what_adding_up_every_sample_would_give() {
        const RATE: f32 = 48_000.0;
        // Longer than all short and some long pieces.
        let answer: Vec<[f32; 2]> = (0..13_001)
            .map(|i| [chance(1, i), chance(2, i)].map(|x| x * (-(i as f32) / 5_000.0).exp()))
            .collect();
        let energy: f32 = answer.iter().flatten().map(|x| x * x).sum::<f32>() / 2.0;
        let room = Some(Arc::new(Room::new(&answer, RATE, RATE)));
        for length in [1.0, 0.4, 0.0] {
            let settings = EffectSettings {
                convolver: ConvolverSettings {
                    length,
                    wait: 0.0,
                    low_cut: 20.0,
                    high_cut: 20_000.0,
                    width: 1.0,
                    mix: 1.0,
                },
                ..Default::default()
            };
            let time = Time {
                len: CONTROL_BLOCK,
                sample_rate: RATE,
                tempo: 120.0,
                coefficient: 1.0,
            };
            let mut convolver = Convolver::new(RATE);
            convolver.set_room(&room);
            // The cuts are part of what goes in.
            let (mut low_cut, mut high_cut) = (Filter::default(), Filter::default());
            low_cut.follow(&FilterShape::high_pass(20.0, FLAT, RATE), &time);
            high_cut.follow(&FilterShape::low_pass(20_000.0, FLAT, RATE), &time);
            let (mut input, mut heard) = (Vec::new(), Vec::new());
            for _ in 0..1_000 {
                let start = heard.len();
                let dry = [3, 4].map(|side| std::array::from_fn(|i| chance(side, start + i)));
                input.extend(
                    (0..CONTROL_BLOCK).map(|i| high_cut.run(low_cut.run([dry[0][i], dry[1][i]]))),
                );
                let mut block = dry;
                convolver.process(&settings, &mut block, &time);
                heard.extend((0..CONTROL_BLOCK).map(|i| [block[0][i], block[1][i]]));
            }
            let fall = SHORTEST * (1.0 - length) * (1.0 - length) / RATE;
            let (mut off, mut all) = (0.0_f64, 0.0_f64);
            // The delay line takes one sample more than the short pieces.
            // Every 37th sample is enough, and all kinds of places come up.
            for i in (0..heard.len()).step_by(37) {
                for side in 0..2 {
                    let Some(newest) = i.checked_sub(SHORT + 1) else {
                        continue;
                    };
                    let wanted: f64 = answer
                        .iter()
                        .take(newest + 1)
                        .enumerate()
                        .map(|(age, h)| {
                            let weight = (-fall * age as f32).exp();
                            f64::from(weight * h[side] * input[newest - age][side])
                        })
                        .sum();
                    let wanted = wanted / f64::from(energy.sqrt());
                    off += (f64::from(heard[i][side]) - wanted).powi(2);
                    all += wanted * wanted;
                }
            }
            let error = 10.0 * (off / all).log10();
            assert!(error < -90.0, "length {length}: {error} dB");
        }
    }
}
