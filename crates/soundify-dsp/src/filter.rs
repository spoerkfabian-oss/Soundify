//! The filter of every note, with a drive in front of it.
//!
//! It runs at the double sample rate, which keeps the drive clean and the curve exact up to
//! the highest tones. Each stage is a state-variable filter without a delay in its feedback
//! (trapezoidal integration), so it stays stable however fast its settings move.

use std::f32::consts::{FRAC_1_SQRT_2, PI};

use crate::buses::CHAINS;
use crate::filter_kinds::{Cells, Family, Setting};
use crate::halfband::{Decimator, Halfband, Interpolator, DOUBLE_BLOCK};
use crate::oscillator::StereoBlock;
use crate::patch::{FilterSettings, FILTER_COUNT, FILTER_SOURCES};
use crate::smoothing::Smoother;
use crate::CONTROL_BLOCK;

/// All sources, and the first filter.
const INPUTS: usize = FILTER_SOURCES + 1;

/// Names of the filter types; the number is the slope in dB per octave. The order is part of
/// saved sounds: never reorder.
pub const FILTER_TYPES: [&str; 27] = [
    "Low 12",
    "Low 24",
    "High 12",
    "High 24",
    "Band 12",
    "Band 24",
    "Notch 12",
    "Notch 24",
    "Peak",
    "Ladder 12",
    "Ladder 24",
    "Comb",
    "Odd Comb",
    "Vowel",
    "Phaser",
    "Morph Band 12",
    "Morph Band 24",
    "Morph Notch 12",
    "Morph Notch 24",
    "Wide Band",
    "Low + Peak",
    "Two Peaks",
    "Two Notches",
    "Dirty 12",
    "Dirty 24",
    "Formant",
    "Ring Mod",
];
/// Place of the peak among them.
const PEAK: usize = 8;
/// First and last of the types that move between others or have two cutoffs.
const COMBINED: (usize, usize) = (15, 22);
/// Loudest the peak gets, in dB, and its quality.
const PEAK_DB: f32 = 21.0;
const PEAK_QUALITY: f32 = 2.0;
/// Loudest each of two peaks gets: they may stand at the same place.
const TWO_PEAKS_DB: f32 = 12.0;
/// Largest distance between two cutoffs, in octaves.
const DISTANCE: f32 = 5.0;

fn family(kind: usize) -> Family {
    match kind {
        0..=PEAK | 15..=22 => Family::Stages,
        9 => Family::Ladder12,
        10 => Family::Ladder24,
        11 => Family::Comb,
        12 => Family::OddComb,
        13 => Family::Vowel,
        14 => Family::Phaser,
        23 => Family::Dirty12,
        24 => Family::Dirty24,
        25 => Family::Formant,
        _ => Family::RingMod,
    }
}

/// Whether [`FilterSettings::morph`] changes this type: the way from low over band or notch
/// to high, the distance of a second cutoff, the vowel, or the share of the plain sound.
pub fn filter_morphs(kind: usize) -> bool {
    (COMBINED.0..=COMBINED.1).contains(&kind) || kind >= 25
}

const STAGES: usize = 2;
/// Quality of the stages of a flat 24 dB filter (Butterworth).
const FLAT_24: [f32; STAGES] = [0.541_196, 1.306_563];
/// Quality at full resonance: one stage, the second of two, both of two.
const SHARPEST: [f32; 3] = [12.0, 16.0, 6.0];
/// Strength of the drive at its maximum.
const MAX_DRIVE: f32 = 5.0;
/// The natural cutoff belongs to this pitch when the filter follows the keys: middle C.
const CENTRE_HZ: f32 = 261.626;
/// Limits of the cutoff in Hz; the upper one also is a share of the sample rate.
const LOWEST_HZ: f32 = 10.0;
const HIGHEST: (f32, f32) = (20_000.0, 0.45);
/// Below this the filter counts as silent.
const SILENCE: f32 = 1.0e-6;

/// What one stage does: its damping and how much of its input, band and low outputs is heard.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Stage {
    damping: f32,
    input: f32,
    /// In units of the damping.
    band: f32,
    low: f32,
    /// Its cutoff against the one of the filter.
    tune: f32,
}

impl Stage {
    /// Passes everything unchanged.
    const OPEN: Self = Self::new([1.0, 0.0, 0.0], 1.0);

    const fn new([input, band, low]: [f32; 3], quality: f32) -> Self {
        Self {
            damping: 1.0 / quality,
            input,
            band,
            low,
            tune: 1.0,
        }
    }

    fn tuned(self, octaves: f32) -> Self {
        Self {
            tune: octaves.exp2(),
            ..self
        }
    }

    fn combine(self, other: Self, f: impl Fn(f32, f32) -> f32) -> Self {
        Self {
            damping: f(self.damping, other.damping),
            input: f(self.input, other.input),
            band: f(self.band, other.band),
            low: f(self.low, other.low),
            tune: f(self.tune, other.tune),
        }
    }
}

fn quality(flat: f32, sharpest: f32, resonance: f32) -> f32 {
    flat * (sharpest / flat).powf(resonance)
}

/// The stages of the types between [`COMBINED`].
fn combined(kind: usize, resonance: f32, morph: f32) -> [Stage; STAGES] {
    let peak = |db: f32| {
        let more = 10.0_f32.powf(resonance * db / 20.0) - 1.0;
        Stage::new([1.0, more, 0.0], PEAK_QUALITY)
    };
    let single = |mix| {
        let quality = quality(FRAC_1_SQRT_2, SHARPEST[2], resonance);
        Stage::new(mix, quality)
    };
    let (low_mix, high_mix, notch_mix) = ([0.0, 0.0, 1.0], [1.0, -1.0, -1.0], [1.0, -1.0, 0.0]);
    let distance = DISTANCE * morph;
    let place = kind - COMBINED.0;
    match place {
        0..=3 => {
            // Low on the left, high on the right; between them both or neither.
            let (low, band, high) = if place < 2 {
                let away = 2.0 * morph - 1.0;
                (-away.min(0.0), 1.0 - away.abs(), away.max(0.0))
            } else {
                ((2.0 - 2.0 * morph).min(1.0), 0.0, (2.0 * morph).min(1.0))
            };
            let mix = [high, band - high, low - high];
            if place.is_multiple_of(2) {
                let quality = quality(FRAC_1_SQRT_2, SHARPEST[0], resonance);
                [Stage::new(mix, quality), Stage::OPEN]
            } else {
                let sharp = quality(FLAT_24[1], SHARPEST[1], resonance);
                [Stage::new(mix, FLAT_24[0]), Stage::new(mix, sharp)]
            }
        }
        4 => [single(high_mix), single(low_mix).tuned(1.0 + distance)],
        5 => [
            Stage::new(low_mix, FRAC_1_SQRT_2),
            peak(PEAK_DB).tuned(-distance),
        ],
        6 => [peak(TWO_PEAKS_DB), peak(TWO_PEAKS_DB).tuned(distance)],
        _ => [single(notch_mix), single(notch_mix).tuned(distance)],
    }
}

/// The stages for a type, a resonance and a morph from 0 to 1.
fn stages(s: &FilterSettings) -> [Stage; STAGES] {
    let (kind, resonance) = (s.kind, s.resonance);
    if kind == PEAK {
        let more = 10.0_f32.powf(resonance * PEAK_DB / 20.0) - 1.0;
        return [Stage::new([1.0, more, 0.0], PEAK_QUALITY), Stage::OPEN];
    } else if (COMBINED.0..=COMBINED.1).contains(&kind) {
        return combined(kind, resonance, s.morph);
    } else if kind > PEAK {
        return [Stage::OPEN; STAGES];
    }
    let mix = match kind / 2 {
        0 => [0.0, 0.0, 1.0],
        1 => [1.0, -1.0, -1.0],
        2 => [0.0, 1.0, 0.0],
        _ => [1.0, -1.0, 0.0],
    };
    let quality = |flat: f32, sharpest: f32| quality(flat, sharpest, resonance);
    let two_stages = kind % 2 == 1;
    if !two_stages {
        [
            Stage::new(mix, quality(FRAC_1_SQRT_2, SHARPEST[0])),
            Stage::OPEN,
        ]
    } else if kind / 2 < 2 {
        [
            Stage::new(mix, FLAT_24[0]),
            Stage::new(mix, quality(FLAT_24[1], SHARPEST[1])),
        ]
    } else {
        [Stage::new(mix, quality(FRAC_1_SQRT_2, SHARPEST[2])); STAGES]
    }
}

/// Cutoff as the filter needs it.
fn warped(hz: f32, sample_rate: f32) -> f32 {
    let highest = HIGHEST.0.min(HIGHEST.1 * sample_rate).max(LOWEST_HZ);
    (PI * hz.clamp(LOWEST_HZ, highest) / (2.0 * sample_rate)).tan()
}

/// How much louder the filter makes a tone of `hz` (linear), for middle C and without the
/// drive.
pub fn filter_gain(settings: &FilterSettings, hz: f32, sample_rate: f32) -> f32 {
    let family = family(settings.kind);
    if family != Family::Stages {
        let set = Setting {
            hz: settings.cutoff_hz,
            resonance: settings.resonance,
            morph: settings.morph,
        };
        return family.gain(set, hz, sample_rate);
    }
    let g = warped(settings.cutoff_hz, sample_rate);
    let w = (PI * hz / (2.0 * sample_rate)).tan() / g;
    stages(settings)
        .iter()
        .map(|s| {
            let w = w / s.tune;
            // (input (1 - w² + jkw) + band jkw + low) / (1 - w² + jkw)
            let (real, imaginary) = (1.0 - w * w, s.damping * w);
            let top = (s.input * real + s.low).hypot((s.input + s.band) * imaginary);
            top / real.hypot(imaginary)
        })
        .product()
}

/// What the filter does during one control block. Shared by all notes.
#[derive(Debug, Clone, Copy)]
pub struct FilterBlock {
    /// In Hz, for middle C.
    cutoff: f32,
    key_tracking: f32,
    sample_rate: f32,
    /// At the start and the end of the block.
    stages: [[Stage; STAGES]; 2],
    drive: [f32; 2],
    family: Family,
    resonance: [f32; 2],
    morph: [f32; 2],
    /// Loudness, which fades while the family changes.
    gain: [f32; 2],
    /// Share of every input that goes through the filter, at the start and the end.
    routes: [[f32; 2]; INPUTS],
}

/// Follows the filter settings without steps.
#[derive(Debug, Clone, Copy, Default)]
pub struct FilterControl {
    /// Octaves above 1 Hz.
    cutoff: Smoother,
    key_tracking: Smoother,
    stages: [Stage; STAGES],
    drive: f32,
    family: Family,
    resonance: f32,
    morph: f32,
    /// 1 is all there, 0 is the moment when the family changes.
    presence: f32,
    routes: [f32; INPUTS],
}

impl FilterControl {
    /// Prepares the next block. `coefficient` is how far to move towards the settings
    /// (1 = jump), `inputs` what goes through the filter.
    pub fn next_block(
        &mut self,
        s: &FilterSettings,
        inputs: &[bool; INPUTS],
        sample_rate: f32,
        coefficient: f32,
    ) -> FilterBlock {
        let jump = coefficient >= 1.0;
        let next = |from: f32, to: f32| {
            let near = (to - from).abs() < SILENCE;
            if jump || near {
                to
            } else {
                from + (to - from) * coefficient
            }
        };
        // Another family has nothing in common with the one before: fade out, change, fade in.
        let wanted = family(s.kind);
        let changes = self.family != wanted;
        let faded = |presence: f32| presence * presence * (3.0 - 2.0 * presence);
        let gain_from = if jump { 1.0 } else { faded(self.presence) };
        if jump || changes && self.presence <= 0.0 {
            self.family = wanted;
            self.stages = stages(s);
            self.presence = f32::from(u8::from(jump));
        } else {
            let step = if changes { -0.5 } else { 0.5 } * coefficient;
            self.presence = (self.presence + step).clamp(0.0, 1.0);
        }
        let targets = if self.family == wanted {
            stages(s)
        } else {
            self.stages
        };
        let resonance = next(self.resonance, s.resonance);
        let morph = next(self.morph, s.morph);
        let ends = std::array::from_fn(|i| self.stages[i].combine(targets[i], next));
        let starts = if jump { ends } else { self.stages };
        let drive = next(self.drive, s.drive * MAX_DRIVE);
        let block = FilterBlock {
            cutoff: self
                .cutoff
                .follow(s.cutoff_hz.max(1.0).log2(), coefficient)
                .exp2(),
            key_tracking: self.key_tracking.follow(s.key_tracking, coefficient),
            sample_rate,
            stages: [starts, ends],
            drive: [if jump { drive } else { self.drive }, drive],
            family: self.family,
            resonance: [if jump { resonance } else { self.resonance }, resonance],
            morph: [if jump { morph } else { self.morph }, morph],
            gain: [gain_from, faded(self.presence)],
            routes: std::array::from_fn(|i| {
                let target = f32::from(u8::from(inputs[i]));
                let end = next(self.routes[i], target);
                let start = if jump { end } else { self.routes[i] };
                self.routes[i] = end;
                [start, end]
            }),
        };
        self.stages = ends;
        self.drive = drive;
        self.resonance = resonance;
        self.morph = morph;
        block
    }
}

impl FilterBlock {
    fn is_used(&self) -> bool {
        self.routes.iter().any(|r| *r != [0.0, 0.0])
    }
}

/// Share of a sound that goes to each effect chain, at the start and the end of a block.
/// Together they are 1.
pub type Way = [[f32; 2]; CHAINS];

/// Lets `render` add a sound to the inputs of the effect chains.
pub fn send(
    way: &Way,
    len: usize,
    chains: &mut [StereoBlock; CHAINS],
    render: impl FnOnce(&mut StereoBlock),
) {
    let mut both = chains.iter_mut().zip(way);
    if let Some((only, _)) = both.find(|(_, share)| **share == [1.0, 1.0]) {
        return render(only);
    }
    let mut sound = [[0.0; CONTROL_BLOCK]; 2];
    render(&mut sound);
    for (chain, share) in chains.iter_mut().zip(way) {
        if *share != [0.0, 0.0] {
            add_share(&sound, *share, len, chain);
        }
    }
}

/// Lets `render` add a source to the inputs `wet` of the filters, to `dry`, or to several of
/// them. What goes through both filters is shared between them.
pub fn route(
    filters: &[FilterBlock; FILTER_COUNT],
    source: usize,
    len: usize,
    dry: &mut StereoBlock,
    wet: &mut [StereoBlock; FILTER_COUNT],
    render: impl FnOnce(&mut StereoBlock),
) {
    let shares = filters
        .each_ref()
        .map(|f| f.routes.get(source).copied().unwrap_or_default());
    match shares {
        [[0.0, 0.0], [0.0, 0.0]] => render(dry),
        [[1.0, 1.0], [0.0, 0.0]] => render(&mut wet[0]),
        [[0.0, 0.0], [1.0, 1.0]] => render(&mut wet[1]),
        [first, second] => {
            let mut sound = [[0.0; CONTROL_BLOCK]; 2];
            render(&mut sound);
            let total = [0, 1].map(|i| (first[i] + second[i]).max(1.0));
            let [first, second] = [first, second].map(|s| [s[0] / total[0], s[1] / total[1]]);
            let past = [0, 1].map(|i| 1.0 - first[i] - second[i]);
            let [wet_1, wet_2] = wet;
            add_share(&sound, past, len, dry);
            add_share(&sound, first, len, wet_1);
            add_share(&sound, second, len, wet_2);
        }
    }
}

/// Lets the sound of the first filter go on to the second one, as far as they are in series.
pub fn pass_on(
    second: &FilterBlock,
    len: usize,
    dry: &mut StereoBlock,
    wet: &mut StereoBlock,
    render: impl FnOnce(&mut StereoBlock),
) {
    let share = second.routes[FILTER_SOURCES];
    if share == [0.0, 0.0] {
        render(dry);
    } else if share == [1.0, 1.0] {
        render(wet);
    } else {
        let mut sound = [[0.0; CONTROL_BLOCK]; 2];
        render(&mut sound);
        add_share(&sound, share.map(|s| 1.0 - s), len, dry);
        add_share(&sound, share, len, wet);
    }
}

fn add_share(sound: &StereoBlock, [start, end]: [f32; 2], len: usize, out: &mut StereoBlock) {
    let step = (end - start) / len.max(1) as f32;
    for (out, sound) in out.iter_mut().zip(sound) {
        let mut share = start;
        for (o, s) in out.iter_mut().zip(sound).take(len) {
            *o += s * share;
            share += step;
        }
    }
}

/// The filter of one note.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Contains sound, at least from before.
    ringing: bool,
    /// Cutoff in Hz at the end of the last block, if there was one.
    hz: Option<f32>,
    family: Family,
    cells: Cells,
    /// Two integrators per stage and side.
    states: [[[f32; 2]; 2]; STAGES],
    interpolator: Interpolator,
    decimator: Decimator,
}

impl Filter {
    /// A silent filter. Allocates.
    pub fn new(sample_rate: f32) -> Self {
        Self {
            cells: Cells::new(sample_rate),
            ..Self::default()
        }
    }

    /// Forgets all sound. Real-time safe.
    pub fn clear(&mut self) {
        self.ringing = false;
        self.forget();
        self.interpolator = Interpolator::default();
        self.decimator = Decimator::default();
    }

    fn forget(&mut self) {
        self.hz = None;
        self.states = Default::default();
        self.cells.clear();
    }

    /// Filters `wet` and adds the result to `out`. `pitch` is the note's in cycles per
    /// sample.
    pub fn render(
        &mut self,
        block: &FilterBlock,
        halfband: &Halfband,
        pitch: f32,
        wet: &StereoBlock,
        len: usize,
        out: &mut StereoBlock,
    ) {
        let used = block.is_used();
        if !used && !self.ringing {
            return;
        }
        let octaves = (pitch * block.sample_rate / CENTRE_HZ).max(1.0e-6).log2();
        let hz = block.cutoff * (octaves * block.key_tracking).exp2();
        let changed = self.family != block.family;
        if changed {
            // Nothing is heard right now.
            self.family = block.family;
            self.forget();
        }
        let from_hz = self.hz.replace(hz).unwrap_or(hz);

        let mut sound = [[0.0; DOUBLE_BLOCK]; 2];
        self.interpolator.run(halfband, wet, len, &mut sound);
        let per_sample = 1.0 / (2 * len).max(1) as f32;
        drive(&mut sound, block.drive, 2 * len);
        if changed {
            // A comb would repeat a sudden start.
            for side in &mut sound {
                for (i, s) in side.iter_mut().enumerate().take(2 * len) {
                    let t = i as f32 * per_sample;
                    *s *= t * t * (3.0 - 2.0 * t);
                }
            }
        }
        if self.family == Family::Stages {
            self.run_stages(block, [from_hz, hz], &mut sound, len);
        } else {
            let ends = [(from_hz, 0), (hz, 1)].map(|(hz, end)| Setting {
                hz,
                resonance: block.resonance[end],
                morph: block.morph[end],
            });
            let rate = block.sample_rate;
            self.cells.run(self.family, ends, rate, &mut sound, 2 * len);
        }
        if block.gain != [1.0, 1.0] {
            let [start, end] = block.gain;
            for side in &mut sound {
                let mut gain = start;
                for s in side.iter_mut().take(2 * len) {
                    *s *= gain;
                    gain += (end - start) * per_sample;
                }
            }
        }
        self.decimator.add(halfband, &sound, len, out);
        self.ringing = true;
        if !used {
            let loud = |s: &f32| s.abs() > SILENCE;
            let rests = self.states.iter().flatten().flatten().any(loud)
                || self.cells.rings()
                || self.interpolator.rings()
                || self.decimator.rings();
            if !rests {
                self.clear();
            }
        }
    }

    fn run_stages(
        &mut self,
        block: &FilterBlock,
        hz: [f32; 2],
        sound: &mut [[f32; DOUBLE_BLOCK]; 2],
        len: usize,
    ) {
        let per_sample = 1.0 / (2 * len).max(1) as f32;
        let [mut g, end] = hz.map(|hz| warped(hz, block.sample_rate));
        let g_step = (end - g) * per_sample;
        let [starts, ends] = &block.stages;
        let [left, right] = sound;
        let mut stages = *starts;
        let steps: [Stage; STAGES] = std::array::from_fn(|i| {
            ends[i].combine(starts[i], |to, from| (to - from) * per_sample)
        });
        for (l, r) in left.iter_mut().zip(right).take(2 * len) {
            let mut x = [*l, *r];
            for ((stage, step), states) in stages.iter_mut().zip(&steps).zip(&mut self.states) {
                let (k, g) = (stage.damping, g * stage.tune);
                let a1 = 1.0 / (1.0 + g * (g + k));
                let a2 = g * a1;
                let a3 = g * a2;
                for (x, [s1, s2]) in x.iter_mut().zip(states) {
                    let v3 = *x - *s2;
                    let band = a1 * *s1 + a2 * v3;
                    let low = *s2 + a2 * *s1 + a3 * v3;
                    *s1 = 2.0 * band - *s1;
                    *s2 = 2.0 * low - *s2;
                    *x = stage.input * *x + stage.band * k * band + stage.low * low;
                }
                *stage = stage.combine(*step, |value, step| value + step);
            }
            [*l, *r] = x;
            g += g_step;
        }

        // Tiny numbers would be slow to compute with.
        for state in self.states.iter_mut().flatten().flatten() {
            if state.abs() < 1.0e-15 {
                *state = 0.0;
            }
        }
    }
}

/// Makes quiet parts louder and rounds loud ones; full scale stays where it is. Without
/// strength nothing changes.
fn drive(sound: &mut [[f32; DOUBLE_BLOCK]; 2], [start, end]: [f32; 2], len: usize) {
    if start == 0.0 && end == 0.0 {
        return;
    }
    let step = (end - start) / len.max(1) as f32;
    for side in sound {
        let mut strength = start;
        for s in side.iter_mut().take(len) {
            let square = strength * strength;
            *s *= ((1.0 + square) / (1.0 + square * *s * *s)).sqrt();
            strength += step;
        }
    }
}
