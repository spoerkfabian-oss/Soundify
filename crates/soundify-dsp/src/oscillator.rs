//! Wavetable oscillator with unison.

use crate::patch::OscillatorSettings;
use crate::smoothing::Smoother;
use crate::wavetable::Wavetable;
use crate::CONTROL_BLOCK;

/// Most unison voices per oscillator.
pub const MAX_UNISON: usize = 16;

/// Stereo output of one control block.
pub type StereoBlock = [[f32; CONTROL_BLOCK]; 2];

/// Gain per side.
type Gains = [f32; 2];

/// What one oscillator does during one control block. Computed once and shared by all notes.
#[derive(Debug, Clone, Copy)]
pub struct OscillatorBlock {
    table: usize,
    position_from: f32,
    position_to: f32,
    /// Pitch factor against the played note, per unison voice.
    ratios: [f32; MAX_UNISON],
    /// Gains per unison voice; zero for voices that are not in use.
    gains: [Gains; MAX_UNISON],
    single: bool,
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
    last_position: f32,
}

impl OscillatorControl {
    /// Prepares the next block. `coefficient` is how far to move towards the settings
    /// (1 = jump).
    pub fn next_block(&mut self, s: &OscillatorSettings, coefficient: f32) -> OscillatorBlock {
        let follow = |smoother: &mut Smoother, target: f32| {
            if coefficient >= 1.0 {
                smoother.snap(target)
            } else {
                smoother.advance(target, coefficient)
            }
        };
        let position = follow(&mut self.position, s.position);
        let position_from = if coefficient >= 1.0 {
            position
        } else {
            self.last_position
        };
        self.last_position = position;
        let cents = follow(&mut self.fine, s.fine_cents)
            + 100.0 * s.semitones as f32
            + 1200.0 * s.octave as f32;
        let detune = follow(&mut self.detune, s.detune_cents);
        let blend = follow(&mut self.blend, s.blend);
        let width = follow(&mut self.width, s.width);
        let pan = follow(&mut self.pan, s.pan);
        let level = follow(&mut self.level, if s.enabled { s.level } else { 0.0 });

        let count = s.unison.clamp(1, MAX_UNISON);
        let mut block = OscillatorBlock {
            table: s.table,
            position_from,
            position_to: position,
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
            let place = place(i, count);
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
    table: usize,
}

impl Default for Oscillator {
    fn default() -> Self {
        Self {
            phases: [0; MAX_UNISON],
            gains: [[0.0; 2]; MAX_UNISON],
            table: 0,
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
        self.table = block.table;
    }

    /// Adds `len` samples (at most a control block) to `out`. `note` is the played pitch in
    /// cycles per sample.
    pub fn render(
        &mut self,
        block: &OscillatorBlock,
        library: &[Wavetable],
        note: f32,
        velocity: f32,
        len: usize,
        out: &mut StereoBlock,
    ) {
        let per_sample = 1.0 / len.max(1) as f32;
        // Switching tables would click: fade out in this block, switch, fade in in the next.
        let switching = self.table != block.table;
        let table = library.get(self.table);
        let [left, right] = out;
        for ((phase, gains), (ratio, target)) in self
            .phases
            .iter_mut()
            .zip(&mut self.gains)
            .zip(block.ratios.iter().zip(&block.gains))
        {
            let target = if switching {
                [0.0; 2]
            } else {
                target.map(|g| g * velocity)
            };
            let from = std::mem::replace(gains, target);
            if from == [0.0; 2] && target == [0.0; 2] {
                continue;
            }
            let pitch = note * ratio;
            // Notes above half the sample rate cannot be played.
            let (Some(table), true) = (table, pitch < 0.5) else {
                continue;
            };
            let view = table.view(pitch);
            let step = (pitch * 4_294_967_296.0) as u32;
            let mut frame = view.frame_position(block.position_from);
            let frame_step = (view.frame_position(block.position_to) - frame) * per_sample;
            let [mut gain_left, mut gain_right] = from;
            let step_left = (target[0] - from[0]) * per_sample;
            let step_right = (target[1] - from[1]) * per_sample;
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
        self.table = block.table;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> OscillatorSettings {
        OscillatorSettings {
            enabled: true,
            table: 0,
            position: 0.0,
            octave: 0,
            semitones: 0,
            fine_cents: 0.0,
            unison: 1,
            detune_cents: 20.0,
            blend: 1.0,
            width: 1.0,
            pan: 0.0,
            level: 1.0,
        }
    }

    fn block(s: OscillatorSettings) -> OscillatorBlock {
        OscillatorControl::default().next_block(&s, 1.0)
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
