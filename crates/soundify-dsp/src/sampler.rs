//! Plays recordings: from start to end, in loops, or as a cloud of short grains. Runs at the
//! double sample rate, like everything that can reach above half of the normal one.

use crate::fm::Ramp;
use crate::halfband::DOUBLE_BLOCK;
use crate::oscillator::{Gains, MAX_UNISON};
use crate::sample::{LevelView, Sample};
use crate::smoothing::Smoother;

/// Ways to play a recording. The order is part of saved sounds: never reorder.
pub const LOOP_MODES: [&str; 4] = ["Once", "Loop", "Ping Pong", "Backwards"];
/// Grains that sound at the same time, per oscillator and note.
const MAX_GRAINS: usize = 16;
/// Length of the blend at the end of a loop.
const BLEND_SECONDS: f32 = 0.01;
/// Fade at places where the recording is cut.
const CUT_SECONDS: f32 = 0.002;
/// Shortest loop in samples of the recording.
const SHORTEST_LOOP: f64 = 64.0;
/// Unison voices begin up to this far apart, or they would add up to a loud burst.
const SPREAD_SECONDS: f32 = 0.01;

/// Settings for playing a recording. Places are parts of its length, from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SampleSettings {
    /// Key at which the recording sounds as it is.
    pub root: f32,
    /// Where notes begin, or where grains come from.
    pub start: f32,
    /// Where it ends.
    pub end: f32,
    /// Place in [`LOOP_MODES`].
    pub loop_mode: usize,
    /// Where loops go back to.
    pub loop_start: f32,
    /// Length of a grain in seconds.
    pub grain_seconds: f32,
    /// Grains per second.
    pub grain_rate: f32,
    /// How far grains come from around the place.
    pub spray: f32,
    /// How fast the place moves; 1 is the speed of the recording.
    pub scan: f32,
    /// Random pitch of the grains in semitones, up or down.
    pub scatter: f32,
    /// Pulls the tones of a recording apart (up to 1) or together (down to -1).
    pub stretch: f32,
    /// Moves all tones by this many times the pitch of the note.
    pub shift: f32,
    /// Leaves out the soft tones; 1 keeps only the loudest.
    pub clean: f32,
    /// How long tones hang on, 0 to 1.
    pub smear: f32,
}

impl Default for SampleSettings {
    fn default() -> Self {
        Self {
            root: 60.0,
            start: 0.0,
            end: 1.0,
            loop_mode: 0,
            loop_start: 0.0,
            grain_seconds: 0.08,
            grain_rate: 25.0,
            spray: 0.02,
            scan: 0.0,
            scatter: 0.0,
            stretch: 0.0,
            shift: 0.0,
            clean: 0.0,
            smear: 0.0,
        }
    }
}

/// What a sampler does during one control block, shared by all notes.
#[derive(Debug, Clone, Copy, Default)]
pub struct SampleBlock {
    settings: SampleSettings,
}

impl SampleBlock {
    pub(crate) fn settings(&self) -> &SampleSettings {
        &self.settings
    }

    /// The places in a recording.
    pub(crate) fn bounds(&self, sample: &Sample) -> Bounds {
        bounds(&self.settings, sample)
    }
}

/// Follows the settings without steps.
#[derive(Debug, Clone, Copy, Default)]
pub struct SampleControl {
    start: Smoother,
    stretch: Smoother,
    shift: Smoother,
}

impl SampleControl {
    /// Prepares the next block.
    pub fn next_block(&mut self, s: &SampleSettings, coefficient: f32) -> SampleBlock {
        SampleBlock {
            settings: SampleSettings {
                start: self.start.follow(s.start, coefficient),
                stretch: self.stretch.follow(s.stretch, coefficient),
                shift: self.shift.follow(s.shift, coefficient),
                ..*s
            },
        }
    }
}

/// What the notes need to know about each other's unison voices.
pub struct Voices<'a> {
    /// Pitch factors against the played note.
    pub ratios: &'a [f32; MAX_UNISON],
    /// Gains at the start and the end of the block.
    pub from: &'a [Gains; MAX_UNISON],
    pub to: &'a [Gains; MAX_UNISON],
    /// Voices in use.
    pub count: usize,
}

impl Voices<'_> {
    /// Pitch factor without the detuning.
    pub fn middle(&self) -> f32 {
        let last = self.count.clamp(1, MAX_UNISON) - 1;
        // The outermost ones lie as far above as below.
        (self.ratios[0] * self.ratios[last]).sqrt()
    }
}

/// One voice on its way through the recording.
#[derive(Debug, Clone, Copy, Default)]
struct Head {
    place: f64,
    backwards: bool,
    /// Bounds, in samples of the recording. They change only where nobody hears it.
    end: f64,
    /// Where the current blend leads to.
    target: Option<f64>,
    over: bool,
}

#[derive(Debug, Clone, Copy, Default)]
struct Grain {
    place: f64,
    /// Pitch factor besides the one of its unison voice.
    ratio: f32,
    voice: usize,
    loudness: f32,
    /// Samples at the double rate; below 0 it has not begun.
    age: i32,
    /// 0 for a free slot.
    len: i32,
}

/// The state of a sampler in one oscillator of one note.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sampler {
    /// The start of the note was not rendered yet.
    fresh: bool,
    /// Chosen when the note began, like the place where it began.
    loop_mode: usize,
    begin: f64,
    heads: [Head; MAX_UNISON],
    grains: [Grain; MAX_GRAINS],
    /// Part of a grain that is already due.
    due: f32,
    /// How far the place has moved, in samples of the recording.
    scanned: f64,
    random: u32,
}

impl Sampler {
    /// Gets ready for a note.
    pub fn start(&mut self, seed: u32) {
        *self = Self {
            fresh: true,
            due: 1.0,
            random: seed | 1,
            ..Self::default()
        };
    }

    /// From 0 to 1.
    fn random(&mut self) -> f32 {
        // xorshift32
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        self.random as f32 / 4_294_967_296.0
    }

    /// Samples of the recording per sample at the normal rate, for a pitch in cycles per
    /// sample.
    fn speed(sample: &Sample, s: &SampleSettings, pitch: f32) -> f32 {
        let root = 440.0 * ((s.root - 69.0) / 12.0).exp2();
        (pitch * sample.rate() / root).clamp(0.0, 1.0e5)
    }

    /// Adds `len` samples at the double rate, played through. `note` is the pitch in cycles
    /// per sample at the normal rate.
    pub fn play(
        &mut self,
        sample: &Sample,
        block: &SampleBlock,
        voices: &Voices,
        note: f32,
        len: usize,
        out: &mut [[f32; DOUBLE_BLOCK]; 2],
    ) {
        let s = &block.settings;
        let mut bounds = bounds(s, sample);
        if std::mem::take(&mut self.fresh) {
            self.loop_mode = s.loop_mode;
            self.begin = bounds.start;
            for i in 0..MAX_UNISON {
                let late = if voices.count == 1 {
                    0.0
                } else {
                    f64::from(self.random() * SPREAD_SECONDS * sample.rate())
                };
                let backwards = s.loop_mode == 3;
                self.heads[i] = Head {
                    place: if backwards {
                        bounds.end - late
                    } else {
                        bounds.start + late
                    },
                    backwards,
                    end: bounds.end,
                    ..Head::default()
                };
            }
        }
        bounds.start = self.begin;
        let mode = self.loop_mode;
        let per_sample = 1.0 / len.max(1) as f32;
        for (i, head) in self.heads.iter_mut().enumerate() {
            let (from, to) = (voices.from[i], voices.to[i]);
            if head.over {
                continue;
            }
            let speed = Self::speed(sample, s, note * voices.ratios[i]);
            let step = f64::from(speed) * 0.5;
            if from == [0.0; 2] && to == [0.0; 2] {
                // Goes on silently, to be in place when it is needed.
                head.advance(step * len as f64, &bounds, mode);
                continue;
            }
            let level = sample.level(speed);
            let mut gain = from;
            let steps = [0, 1].map(|side| (to[side] - from[side]) * per_sample);
            let [left, right] = &mut *out;
            let way = step * len as f64;
            if head.is_undisturbed(way, &bounds, mode) {
                // The usual case, without decisions per sample.
                let mut run = level.run(head.place, if head.backwards { -step } else { step });
                for (l, r) in left.iter_mut().zip(right).take(len) {
                    let [a, b] = run.next();
                    *l += a * gain[0];
                    *r += b * gain[1];
                    gain[0] += steps[0];
                    gain[1] += steps[1];
                }
                head.advance(way, &bounds, mode);
                continue;
            }
            for (l, r) in left.iter_mut().zip(right).take(len) {
                let [a, b] = head.read(&level, &bounds, mode);
                *l += a * gain[0];
                *r += b * gain[1];
                gain[0] += steps[0];
                gain[1] += steps[1];
                head.advance(step, &bounds, mode);
            }
        }
    }

    /// Adds `len` samples at the double rate as grains. `sample_rate` is the normal one.
    #[allow(clippy::too_many_arguments)]
    pub fn cloud(
        &mut self,
        sample: &Sample,
        block: &SampleBlock,
        voices: &Voices,
        note: f32,
        sample_rate: f32,
        len: usize,
        out: &mut [[f32; DOUBLE_BLOCK]; 2],
    ) {
        let seconds = 0.5 / sample_rate.max(1.0);
        let s = &block.settings;
        self.fresh = false;
        let grain_len = (s.grain_seconds.clamp(0.002, 2.0) / seconds).max(8.0);
        let rate = s.grain_rate.clamp(0.1, 1_000.0) * seconds;
        // Overlapping grains are unrelated, so their powers add up.
        let overlap = (rate * grain_len).clamp(1.0, MAX_GRAINS as f32);
        let count = voices.count.clamp(1, MAX_UNISON);
        let loudness = (count as f32 / overlap).sqrt();
        let total = sample.len() as f64;
        for i in 0..len {
            self.due += rate;
            if self.due < 1.0 {
                continue;
            }
            self.due -= self.due.floor();
            // Always the same amount of random numbers.
            let [spray, scatter, voice] = std::array::from_fn(|_| self.random());
            if let Some(free) = self.grains.iter_mut().find(|g| g.len == 0) {
                let center = f64::from(s.start) * total + self.scanned;
                let away = f64::from((spray * 2.0 - 1.0) * s.spray) * total;
                let ratio = ((scatter * 2.0 - 1.0) * s.scatter / 12.0).exp2();
                let voice = ((voice * count as f32) as usize).min(MAX_UNISON - 1);
                // It must not run over the end of the recording.
                let speed = Self::speed(sample, s, note * voices.ratios[voice] * ratio);
                let last = (total - f64::from(0.5 * speed * grain_len)).max(0.0);
                let place = (center + away).rem_euclid(total.max(1.0));
                *free = Grain {
                    place: place.min(last),
                    ratio,
                    voice,
                    loudness,
                    age: -(i as i32),
                    len: grain_len as i32,
                };
            }
        }
        let moved = f64::from(s.scan * sample.rate() * seconds) * len as f64;
        self.scanned = (self.scanned + moved).rem_euclid(total.max(1.0));

        let per_sample = 1.0 / len.max(1) as f32;
        for grain in self.grains.iter_mut().filter(|g| g.len > 0) {
            let (from, to) = (voices.from[grain.voice], voices.to[grain.voice]);
            let speed = Self::speed(sample, s, note * voices.ratios[grain.voice] * grain.ratio);
            let level = sample.level(speed);
            let step = f64::from(speed) * 0.5;
            let part = 1.0 / grain.len as f32;
            let cut = f64::from(CUT_SECONDS * sample.rate());
            let gain = [0, 1].map(|side| Ramp {
                from: from[side] * grain.loudness,
                to: to[side] * grain.loudness,
            });
            let [left, right] = &mut *out;
            if total - grain.place - step * len as f64 >= cut {
                // The usual case: far from the end of the recording.
                let late = usize::try_from(-grain.age).unwrap_or(0).min(len);
                let first = (grain.age + late as i32) as f32;
                let mut run = level.run(grain.place, step);
                let sides = left.iter_mut().zip(right).take(len).skip(late);
                let mut along = late as f32 * per_sample;
                for (i, (l, r)) in sides.enumerate() {
                    let t = (first + i as f32) * part;
                    let bow = (4.0 * t * (1.0 - t)).max(0.0);
                    let window = bow * bow;
                    let [a, b] = run.next();
                    *l += a * window * (gain[0].from + (gain[0].to - gain[0].from) * along);
                    *r += b * window * (gain[1].from + (gain[1].to - gain[1].from) * along);
                    along += per_sample;
                }
                grain.place += step * (len - late) as f64;
                grain.age += len as i32;
                if grain.age >= grain.len {
                    grain.len = 0;
                }
                continue;
            }
            for (i, (l, r)) in left.iter_mut().zip(right).take(len).enumerate() {
                if grain.age >= 0 {
                    let t = grain.age as f32 * part;
                    let bow = (4.0 * t * (1.0 - t)).max(0.0);
                    // A grain can be longer than the recording, or rise in pitch.
                    let edge = ((total - grain.place) / cut).clamp(0.0, 1.0) as f32;
                    let window = bow * bow * edge;
                    let along = i as f32 * per_sample;
                    let [a, b] = level.read(grain.place);
                    *l += a * window * (gain[0].from + (gain[0].to - gain[0].from) * along);
                    *r += b * window * (gain[1].from + (gain[1].to - gain[1].from) * along);
                    grain.place += step;
                }
                grain.age += 1;
            }
            if grain.age >= grain.len {
                grain.len = 0;
            }
        }
    }
}

/// Places in samples of the recording.
pub(crate) struct Bounds {
    pub start: f64,
    pub end: f64,
    pub loop_start: f64,
    /// Lengths of the blend of a loop and of the fades where it is cut.
    blend: f64,
    cut: f64,
}

fn bounds(s: &SampleSettings, sample: &Sample) -> Bounds {
    let (total, rate) = (sample.len() as f64, sample.rate());
    let place = |part: f32| f64::from(part.clamp(0.0, 1.0)) * total;
    let end = place(s.end).max(SHORTEST_LOOP);
    let loop_start = place(s.loop_start).min(end - SHORTEST_LOOP);
    let samples = |seconds: f32| f64::from(seconds * rate);
    let whole = loop_start <= 0.0 && end >= total;
    let blend = if whole && sample.is_seamless() {
        0.0
    } else {
        samples(BLEND_SECONDS).min(0.5 * (end - loop_start))
    };
    // The blend needs the sound in front of the loop.
    let loop_start = loop_start.max(blend);
    Bounds {
        start: place(s.start).min(end - SHORTEST_LOOP),
        end,
        loop_start,
        blend,
        cut: samples(CUT_SECONDS),
    }
}

impl Head {
    /// Whether it plays the recording as it is while it moves by `way`: no blend, fade or turn.
    fn is_undisturbed(&self, way: f64, b: &Bounds, mode: usize) -> bool {
        let left = if self.backwards {
            let start = if mode == 2 {
                b.loop_start.min(self.end)
            } else {
                b.start
            };
            self.place - start
        } else {
            self.end - self.place
        };
        let needed = match mode {
            1 => b.blend,
            2 => 0.0,
            _ => b.cut,
        };
        self.target.is_none() && left - way > needed
    }

    #[inline]
    fn read(&self, level: &LevelView, b: &Bounds, mode: usize) -> [f32; 2] {
        let sound = level.read(self.place);
        match (mode, self.target) {
            (1, Some(target)) => {
                let left = self.end - self.place;
                let new = (1.0 - left / b.blend.max(1.0)).clamp(0.0, 1.0) as f32;
                let next = level.read(target - left);
                [0, 1].map(|side| sound[side] + (next[side] - sound[side]) * new)
            }
            (1 | 2, _) => sound,
            _ => {
                // Quiet where it is cut off.
                let left = if self.backwards {
                    self.place - b.start
                } else {
                    self.end - self.place
                };
                let gain = (left / b.cut).clamp(0.0, 1.0) as f32;
                sound.map(|s| s * gain)
            }
        }
    }

    #[inline]
    fn advance(&mut self, step: f64, b: &Bounds, mode: usize) {
        self.place += if self.backwards { -step } else { step };
        match mode {
            1 => {
                if self.target.is_none() && self.place >= self.end - b.blend {
                    self.target = Some(b.loop_start);
                }
                if self.place >= self.end {
                    // Very fast ones can pass the whole loop at once.
                    let length = (b.end - b.loop_start).max(SHORTEST_LOOP);
                    let beyond = (self.place - self.end).rem_euclid(length);
                    self.place = self.target.unwrap_or(b.loop_start) + beyond;
                    // Its new end, unless the loop was made shorter meanwhile.
                    self.end = b.end.max(self.place + 1.0);
                    self.target = None;
                    self.backwards = false;
                }
            }
            2 => {
                if !self.backwards && self.place >= self.end {
                    self.backwards = true;
                    self.place = 2.0 * self.end - self.place;
                } else if self.backwards && self.place <= b.loop_start.min(self.end) {
                    self.backwards = false;
                    self.end = b.end.max(self.place + 1.0);
                }
                if !self.place.is_finite() || self.place < -b.end {
                    self.place = b.loop_start;
                }
            }
            _ => {
                let start = if self.backwards { b.start } else { 0.0 };
                self.over = self.place >= self.end && !self.backwards || self.place < start;
            }
        }
    }
}
