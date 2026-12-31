//! The settings of a sound, as plain values the engine reads.

use crate::buses::{SideChain, SplitSettings, SIDE_CHAINS};
use crate::effects::EffectSettings;
use crate::envelope::EnvelopeSettings;
use crate::sampler::SampleSettings;
use crate::voicing::VoicingSettings;
use crate::warp::WarpMode;

/// Number of wavetable oscillators (A, B and C).
pub const OSCILLATOR_COUNT: usize = 3;

/// The oscillator whose wave modulates each oscillator with FM: B modulates A, A the others.
pub const MODULATORS: [usize; OSCILLATOR_COUNT] = [1, 0, 0];

/// Settings of one wavetable oscillator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OscillatorSettings {
    /// Off means silent and free of cost.
    pub enabled: bool,
    /// Index into the built-in wavetables.
    pub table: usize,
    /// Plays the oscillator's own wavetable instead, if there is one.
    pub own_table: bool,
    /// Wavetable position, 0 (first frame) to 1 (last frame).
    pub position: f32,
    /// What happens to the waveform before it is played.
    pub warp: WarpMode,
    /// Strength of the warp, 0 to 1.
    pub warp_amount: f32,
    /// A second warp of what the first one made.
    pub warp_2: WarpMode,
    /// Its strength, 0 to 1.
    pub warp_2_amount: f32,
    /// Transposition in octaves.
    pub octave: i32,
    /// Transposition in semitones.
    pub semitones: i32,
    /// Fine tuning in cents.
    pub fine_cents: f32,
    /// Transposition in semitones that glides, for modulation.
    pub pitch: f32,
    /// Number of unison voices, 1 to [`MAX_UNISON`](crate::MAX_UNISON).
    pub unison: usize,
    /// How far the outermost unison voices are detuned, in cents.
    pub detune_cents: f32,
    /// Level of the detuned unison voices against the centre ones, 0 to 1.
    pub blend: f32,
    /// Stereo spread of the unison voices, 0 (mono) to 1 (full).
    pub width: f32,
    /// -1 (left) to 1 (right).
    pub pan: f32,
    /// Linear gain.
    pub level: f32,
    /// Place in [`OSCILLATOR_KINDS`].
    pub kind: usize,
    /// For playing a recording.
    pub sample: SampleSettings,
}

/// What an oscillator can be. The order is part of saved sounds: never reorder.
pub const OSCILLATOR_KINDS: [&str; 5] = ["Wavetable", "Sample", "Grains", "Spectral", "Instrument"];

impl OscillatorSettings {
    /// A single plain voice in the centre at full level.
    pub fn plain(table: usize) -> Self {
        Self {
            enabled: true,
            table,
            own_table: false,
            position: 0.0,
            warp: WarpMode::Off,
            warp_amount: 0.0,
            warp_2: WarpMode::Off,
            warp_2_amount: 0.0,
            octave: 0,
            semitones: 0,
            fine_cents: 0.0,
            pitch: 0.0,
            unison: 1,
            detune_cents: 0.0,
            blend: 0.0,
            width: 0.0,
            pan: 0.0,
            level: 1.0,
            kind: 0,
            sample: SampleSettings::default(),
        }
    }

    /// Both warps with their strengths.
    pub(crate) fn warps(&self) -> [(WarpMode, f32); 2] {
        [
            (self.warp, self.warp_amount),
            (self.warp_2, self.warp_2_amount),
        ]
    }

    /// Transposition in semitones, without the fine tuning.
    pub(crate) fn semitone_shift(&self) -> f32 {
        self.semitones as f32 + 12.0 * self.octave as f32
    }
}

/// Names of the sub oscillator's shapes, in the order of the first built-in wavetable. Part
/// of saved sounds: never reorder.
pub const SUB_SHAPES: [&str; 4] = ["Sine", "Triangle", "Saw", "Square"];

/// Settings of the sub oscillator: one plain voice in the centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubSettings {
    /// Off means silent and free of cost.
    pub enabled: bool,
    /// Index into [`SUB_SHAPES`].
    pub shape: usize,
    /// Transposition in octaves.
    pub octave: i32,
    /// Linear gain.
    pub level: f32,
}

impl SubSettings {
    /// The wavetable oscillator that sounds like this: the first built-in table holds
    /// exactly these shapes.
    pub(crate) fn as_oscillator(&self) -> OscillatorSettings {
        OscillatorSettings {
            enabled: self.enabled,
            position: self.shape as f32 / (SUB_SHAPES.len() - 1) as f32,
            octave: self.octave,
            level: self.level,
            ..OscillatorSettings::plain(0)
        }
    }
}

/// Settings of the noise source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoiseSettings {
    /// Off means silent and free of cost.
    pub enabled: bool,
    /// Index into [`NOISE_KINDS`](crate::NOISE_KINDS).
    pub kind: usize,
    /// Linear gain.
    pub level: f32,
}

/// Sources that can go through the filters: oscillators A and B, sub oscillator, noise,
/// oscillator C.
pub const FILTER_SOURCES: usize = OSCILLATOR_COUNT + 2;
/// Place of each oscillator among the sources of the filters.
pub(crate) const OSCILLATOR_PLACES: [usize; OSCILLATOR_COUNT] = [0, 1, 4];
pub(crate) const SUB_PLACE: usize = 2;
pub(crate) const NOISE_PLACE: usize = 3;
/// Number of filters.
pub const FILTER_COUNT: usize = 2;

/// Everything that is sent to one of the effect chains: sources and filters.
pub const OUTPUTS: usize = FILTER_SOURCES + FILTER_COUNT;

/// Settings of a filter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FilterSettings {
    /// Off means that nothing goes through it; free of cost.
    pub enabled: bool,
    /// Index into [`FILTER_TYPES`](crate::FILTER_TYPES).
    pub kind: usize,
    /// Cutoff frequency for middle C.
    pub cutoff_hz: f32,
    /// 0 (flat) to 1 (sharp peak).
    pub resonance: f32,
    /// Distortion in front of the filter, 0 (none) to 1.
    pub drive: f32,
    /// How far the cutoff follows the keys, 0 (not) to 1 (as much as the pitch).
    pub key_tracking: f32,
    /// 0 to 1: what it does depends on the type, see
    /// [`filter_morphs`](crate::filter_morphs).
    pub morph: f32,
    /// Which sources go through the filter; the others go past it.
    pub sources: [bool; FILTER_SOURCES],
}

impl Default for FilterSettings {
    /// Off, and open for all sources.
    fn default() -> Self {
        Self {
            enabled: false,
            kind: 0,
            cutoff_hz: 1_000.0,
            resonance: 0.0,
            drive: 0.0,
            key_tracking: 0.0,
            morph: 0.0,
            sources: [true; FILTER_SOURCES],
        }
    }
}

/// All settings of a sound.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Patch {
    /// Oscillators A, B and C.
    pub oscillators: [OscillatorSettings; OSCILLATOR_COUNT],
    /// Sub oscillator.
    pub sub: SubSettings,
    /// Noise source.
    pub noise: NoiseSettings,
    /// The filters of every note. A source that goes through both is shared between them.
    pub filters: [FilterSettings; FILTER_COUNT],
    /// Everything that leaves the first filter goes through the second one.
    pub filters_in_series: bool,
    /// The envelope that shapes the volume of every note.
    pub amp_envelope: EnvelopeSettings,
    /// The effects that all notes go through together.
    pub effects: EffectSettings,
    /// The chains of effects beside the main one.
    pub side_chains: [SideChain; SIDE_CHAINS],
    /// Shares the main sound between the chains.
    pub split: SplitSettings,
    /// The chain that each of [`OUTPUTS`] places goes to: the sources in the order of
    /// [`FilterSettings::sources`] as far as they go past the filters, then the filters. The
    /// main one for unknown ones.
    pub outputs: [usize; OUTPUTS],
    /// Linear output gain.
    pub master_gain: f32,
    /// How far pitch bend goes, in semitones.
    pub bend_range: f32,
    /// How notes follow each other.
    pub voicing: VoicingSettings,
}

impl Patch {
    /// What goes into a filter: the sources, and in the last place the first filter.
    pub(crate) fn filter_inputs(&self, which: usize) -> [bool; FILTER_SOURCES + 1] {
        let [first, second] = &self.filters;
        let takes = |f: &FilterSettings, i: usize| f.enabled && f.sources.get(i) == Some(&true);
        std::array::from_fn(|i| {
            if which == 0 {
                takes(first, i)
            } else if i == FILTER_SOURCES {
                second.enabled && self.filters_in_series
            } else {
                // In series, the sources of the first filter arrive through it.
                takes(second, i) && !(self.filters_in_series && takes(first, i))
            }
        })
    }
}
