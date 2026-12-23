//! Wavetable oscillator with unison.

use crate::fm::{fm_depth, Fm, FmInput, Ramp};
use crate::halfband::Halfband;
use crate::patch::{OscillatorSettings, OSCILLATOR_COUNT};
use crate::smoothing::Smoother;
use crate::tables::{TableRef, Tables};
use crate::warp::{WarpMode, WarpedCycle};
use crate::wavetable::Wavetable;
use crate::CONTROL_BLOCK;

/// Most unison voices per oscillator.
pub const MAX_UNISON: usize = 16;

/// Stereo output of one control block.
pub type StereoBlock = [[f32; CONTROL_BLOCK]; 2];

/// Gain per side.
pub type Gains = [f32; 2];

/// A waveform an oscillator can read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wave {
    /// A wavetable as it is.
    Table(TableRef),
    /// The reshaped cycle of oscillator A (0) or B (1).
    Warped(usize),
}

/// What an oscillator plays. A change of it is faded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    wave: Wave,
    /// The wave of the other oscillator that modulates the frequency.
    modulator: Option<Wave>,
}

impl Source {
    /// What oscillator `which` plays with these settings.
    pub fn of(
        which: usize,
        oscillators: &[OscillatorSettings; OSCILLATOR_COUNT],
        tables: &Tables,
    ) -> Self {
        let [a, b] = oscillators;
        let (own, other) = if which == 0 { (a, b) } else { (b, a) };
        let wave = |which: usize, s: &OscillatorSettings| {
            if s.warp.reshapes_cycle() {
                Wave::Warped(which)
            } else {
                Wave::Table(tables.choose(which, s))
            }
        };
        Self {
            wave: wave(which, own),
            modulator: (own.warp == WarpMode::Fm).then(|| wave(1 - which.min(1), other)),
        }
    }

    /// Only a built-in table.
    pub fn table(index: usize) -> Self {
        Self {
            wave: Wave::Table(TableRef::BuiltIn(index)),
            modulator: None,
        }
    }
}

/// All waveforms and helpers that the notes share.
#[derive(Debug, Clone, Copy)]
pub struct Waves<'a> {
    /// All wavetables.
    pub tables: &'a Tables,
    /// The reshaped cycles of oscillators A and B.
    pub warped: &'a [WarpedCycle; OSCILLATOR_COUNT],
    /// Filter for the double sample rate.
    pub halfband: &'a Halfband,
}

impl<'a> Waves<'a> {
    fn get(&self, wave: Wave) -> Option<&'a Wavetable> {
        match wave {
            Wave::Table(table) => self.tables.get(table),
            Wave::Warped(which) => self.warped.get(which).map(WarpedCycle::table),
        }
    }
}

/// What one oscillator does during one control block. Computed once and shared by all notes.
#[derive(Debug, Clone, Copy)]
pub struct OscillatorBlock {
    source: Source,
    /// Position in unwarped tables.
    position: Ramp,
    /// Position in the reshaped cycle.
    warped_position: Ramp,
    /// Phase shift by frequency modulation, in cycles.
    fm_depth: Ramp,
    /// Pitch factor against the played note without unison detune.
    ratio: f32,
    /// Pitch factor against the played note, per unison voice.
    ratios: [f32; MAX_UNISON],
    /// Gains per unison voice; zero for voices that are not in use.
    gains: [Gains; MAX_UNISON],
    single: bool,
}

impl OscillatorBlock {
    fn position_in(&self, wave: Wave) -> Ramp {
        match wave {
            Wave::Table(_) => self.position,
            Wave::Warped(_) => self.warped_position,
        }
    }
}

/// Follows the settings of one oscillator without steps.
#[derive(Debug, Clone, Copy, Default)]
pub struct OscillatorControl {
    position: Smoother,
    fine: Smoother,
    detune: Smoother,
    blend: Smoother,
    width: Smoother,
    pan: Smoother,
    level: Smoother,
    fm_depth: Smoother,
    last_position: f32,
    last_fm_depth: f32,
}

impl OscillatorControl {
    /// Prepares the next block. `coefficient` is how far to move towards the settings
    /// (1 = jump). `warped_position` is the position in the reshaped cycle.
    pub fn next_block(
        &mut self,
        s: &OscillatorSettings,
        source: Source,
        warped_position: Ramp,
        coefficient: f32,
    ) -> OscillatorBlock {
        let position = self.position.follow(s.position, coefficient);
        let depth = self.fm_depth.follow(fm_depth(s.warp_amount), coefficient);
        let ramp = |last: &mut f32, to: f32| {
            let last = std::mem::replace(last, to);
            let from = if coefficient >= 1.0 { to } else { last };
            Ramp { from, to }
        };
        let position = ramp(&mut self.last_position, position);
        let fm_depth = ramp(&mut self.last_fm_depth, depth);
        let cents = self.fine.follow(s.fine_cents, coefficient) + 100.0 * s.semitone_shift();
        let detune = self.detune.follow(s.detune_cents, coefficient);
        let blend = self.blend.follow(s.blend, coefficient);
        let width = self.width.follow(s.width, coefficient);
        let pan = self.pan.follow(s.pan, coefficient);
        let level = self
            .level
            .follow(if s.enabled { s.level } else { 0.0 }, coefficient);

        let count = s.unison.clamp(1, MAX_UNISON);
        let mut block = OscillatorBlock {
            source,
            position,
            warped_position,
            fm_depth,
            ratio: (cents / 1200.0).exp2(),
            ratios: [1.0; MAX_UNISON],
            gains: [[0.0; 2]; MAX_UNISON],
            single: count == 1,
        };
        // Unison voices have unrelated phases, so their powers add up, not their levels.
        let power: f32 = (0..count)
            .map(|i| voice_level(i, count, blend).powi(2))
            .sum();
        let level = level / power.max(1.0e-6).sqrt();
        for (i, (ratio, gains)) in block.ratios.iter_mut().zip(&mut block.gains).enumerate() {
            // Voices not in use stay at the edge: they may still fade out there.
            let place = place(i, count).min(1.0);
            *ratio = ((cents + place * detune) / 1200.0).exp2();
            if i < count {
                // A low voice and its high partner go to opposite sides; every other pair is
                // swapped, so both sides get low and high voices.
                let pair = i.min(count - 1 - i);
                let side = if pair % 2 == 0 { place } else { -place };
                let [left, right] = pan_gains(pan + side * width * (1.0 - pan.abs()));
                let level = level * voice_level(i, count, blend);
                *gains = [left * level, right * level];
            }
        }
        block
    }
}

/// Where unison voice `i` of `count` sits, from -1 (lowest) to 1 (highest).
fn place(i: usize, count: usize) -> f32 {
    if count < 2 {
        0.0
    } else {
        2.0 * i as f32 / (count - 1) as f32 - 1.0
    }
}

/// The one or two centre voices are always at full level, the others follow `blend`.
fn voice_level(i: usize, count: usize, blend: f32) -> f32 {
    if i == count / 2 || i == (count - 1) / 2 {
        1.0
    } else {
        blend
    }
}

/// Constant-power panning: both sides are 3 dB down in the centre.
fn pan_gains(pan: f32) -> Gains {
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    [angle.cos(), angle.sin()]
}

/// The state of one oscillator in one note.
#[derive(Debug, Clone, Copy)]
pub struct Oscillator {
    /// The whole `u32` range is one cycle, so phases wrap by themselves and never lose
    /// precision.
    phases: [u32; MAX_UNISON],
    gains: [Gains; MAX_UNISON],
    source: Source,
    fm: Fm,
}

impl Default for Oscillator {
    fn default() -> Self {
        Self {
            phases: [0; MAX_UNISON],
            gains: [[0.0; 2]; MAX_UNISON],
            source: Source::table(0),
            fm: Fm::default(),
        }
    }
}

impl Oscillator {
    /// Gets ready for a note that starts from silence. A single voice always starts at the
    /// same phase, which gives every note the same attack; unison voices start anywhere,
    /// also those not in use yet: if they came in together later, they would add up to a
    /// loud burst.
    pub fn start(
        &mut self,
        block: &OscillatorBlock,
        velocity: f32,
        mut random: impl FnMut() -> u32,
    ) {
        for phase in &mut self.phases {
            *phase = random();
        }
        if let (true, Some(first)) = (block.single, self.phases.first_mut()) {
            *first = 0;
        }
        self.gains = block.gains.map(|g| g.map(|g| g * velocity));
        self.source = block.source;
        self.fm.start();
    }

    /// Adds `len` samples (at most a control block) to `out`. `other` is the block of the
    /// oscillator that can modulate this one, `note` the played pitch in cycles per sample.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        block: &OscillatorBlock,
        other: &OscillatorBlock,
        waves: &Waves,
        note: f32,
        velocity: f32,
        len: usize,
        out: &mut StereoBlock,
    ) {
        // Switching the source would click: fade out in this block, switch, fade in in the
        // next.
        let switching = self.source != block.source;
        let targets = if switching {
            [[0.0; 2]; MAX_UNISON]
        } else {
            block.gains.map(|g| g.map(|g| g * velocity))
        };
        let from = std::mem::replace(&mut self.gains, targets);
        let Source { wave, modulator } = self.source;
        let silent = from == targets && targets == [[0.0; 2]; MAX_UNISON];
        let table = waves.get(wave).filter(|_| !silent);
        let position = block.position_in(wave);
        let modulator = modulator.and_then(|m| Some((waves.get(m)?, other.position_in(m))));
        // Notes above half the sample rate cannot be played.
        let audible = |ratio: &f32| note * ratio < 0.5;
        let voices = self
            .phases
            .iter_mut()
            .zip(&block.ratios)
            .zip(from.iter().zip(&targets))
            .filter(|((_, ratio), _)| audible(ratio))
            .map(|((phase, ratio), (from, to))| (phase, *ratio, *from, *to));
        match (table, modulator) {
            (Some(table), Some(modulator)) => {
                let input = FmInput {
                    carrier: (table, position),
                    modulator,
                    depth: block.fm_depth,
                    pitch: note,
                    modulator_pitch: note * other.ratio,
                };
                let highest = block
                    .ratios
                    .iter()
                    .copied()
                    .filter(audible)
                    .fold(0.0, f32::max);
                self.fm
                    .render(&input, voices, highest, waves.halfband, len, out);
            }
            (table, _) => {
                if let Some(table) = table {
                    render_plain(table, position, voices, note, len, out);
                }
                self.fm.finish(waves.halfband, len, out);
            }
        }
        if switching {
            self.source = block.source;
            self.fm.forget_levels();
        }
    }
}

/// Adds unison voices that read `table` at the normal sample rate.
fn render_plain<'a>(
    table: &Wavetable,
    position: Ramp,
    voices: impl Iterator<Item = (&'a mut u32, f32, Gains, Gains)>,
    note: f32,
    len: usize,
    out: &mut StereoBlock,
) {
    let per_sample = 1.0 / len.max(1) as f32;
    let [left, right] = out;
    for (phase, ratio, from, to) in voices {
        if from == [0.0; 2] && to == [0.0; 2] {
            continue;
        }
        let pitch = note * ratio;
        let view = table.view(pitch);
        let step = (pitch * 4_294_967_296.0) as u32;
        let mut frame = view.frame_position(position.from);
        let frame_step = (view.frame_position(position.to) - frame) * per_sample;
        let [mut gain_left, mut gain_right] = from;
        let step_left = (to[0] - from[0]) * per_sample;
        let step_right = (to[1] - from[1]) * per_sample;
        for (l, r) in left.iter_mut().zip(right.iter_mut()).take(len) {
            let s = view.read(*phase, frame);
            *l += s * gain_left;
            *r += s * gain_right;
            *phase = phase.wrapping_add(step);
            frame += frame_step;
            gain_left += step_left;
            gain_right += step_right;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> OscillatorSettings {
        OscillatorSettings {
            detune_cents: 20.0,
            blend: 1.0,
            width: 1.0,
            ..OscillatorSettings::plain(0)
        }
    }

    fn block(s: OscillatorSettings) -> OscillatorBlock {
        OscillatorControl::default().next_block(&s, Source::table(0), Ramp::default(), 1.0)
    }

    fn power(b: &OscillatorBlock) -> f32 {
        b.gains.iter().flatten().map(|g| g * g).sum()
    }

    #[test]
    fn unison_keeps_the_loudness() {
        for unison in 1..=MAX_UNISON {
            for blend in [0.0, 0.4, 1.0] {
                let p = power(&block(OscillatorSettings {
                    unison,
                    blend,
                    ..settings()
                }));
                assert!(
                    (p - 1.0).abs() < 1.0e-4,
                    "{unison} voices, blend {blend}: {p}"
                );
            }
        }
    }

    #[test]
    fn detune_spreads_the_voices_evenly_around_the_note() {
        let b = block(OscillatorSettings {
            unison: 3,
            ..settings()
        });
        let cents = b.ratios.map(|r| 1200.0 * r.log2());
        assert!((cents[0] + 20.0).abs() < 0.01);
        assert!(cents[1].abs() < 0.01);
        assert!((cents[2] - 20.0).abs() < 0.01);
    }

    #[test]
    fn voices_not_in_use_stay_inside_the_detune() {
        let b = block(OscillatorSettings {
            unison: 2,
            ..settings()
        });
        assert!(b.ratios.iter().all(|r| 1200.0 * r.log2() < 20.01));
    }

    #[test]
    fn width_zero_is_mono_and_panning_moves_everything() {
        let mono = block(OscillatorSettings {
            unison: 7,
            width: 0.0,
            ..settings()
        });
        assert!(mono.gains.iter().all(|[l, r]| (l - r).abs() < 1.0e-6));
        let left = block(OscillatorSettings {
            unison: 7,
            pan: -1.0,
            ..settings()
        });
        assert!(left.gains.iter().all(|[_, r]| r.abs() < 1.0e-6));
    }

    #[test]
    fn a_stereo_unison_is_equally_loud_on_both_sides() {
        for unison in 2..=MAX_UNISON {
            let b = block(OscillatorSettings {
                unison,
                ..settings()
            });
            let side = |i: usize| b.gains.iter().map(|g| g[i] * g[i]).sum::<f32>();
            assert!(
                (side(0) - side(1)).abs() < 1.0e-4,
                "{unison}: {} {}",
                side(0),
                side(1)
            );
        }
    }

    #[test]
    fn transposition_adds_up() {
        let b = block(OscillatorSettings {
            octave: -1,
            semitones: 7,
            fine_cents: 50.0,
            ..settings()
        });
        assert!((1200.0 * b.ratios[0].log2() + 450.0).abs() < 0.01);
    }
}
