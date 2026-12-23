//! The settings of a sound, as plain values the engine reads.

use crate::envelope::EnvelopeSettings;
use crate::warp::WarpMode;

/// Number of wavetable oscillators (A and B).
pub const OSCILLATOR_COUNT: usize = 2;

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
    /// Transposition in octaves.
    pub octave: i32,
    /// Transposition in semitones.
    pub semitones: i32,
    /// Fine tuning in cents.
    pub fine_cents: f32,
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
}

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
            octave: 0,
            semitones: 0,
            fine_cents: 0.0,
            unison: 1,
            detune_cents: 0.0,
            blend: 0.0,
            width: 0.0,
            pan: 0.0,
            level: 1.0,
        }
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

/// What the noise source plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoiseSound {
    /// Calculated noise.
    Noise,
    /// The user's own sample. Silent if there is none.
    OwnSample,
    /// Index into [`FACTORY_SAMPLES`](crate::FACTORY_SAMPLES).
    Sample(usize),
}

/// Settings of the noise source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoiseSettings {
    /// Off means silent and free of cost.
    pub enabled: bool,
    /// What it plays.
    pub sound: NoiseSound,
    /// Kind of calculated noise: index into [`NOISE_KINDS`](crate::NOISE_KINDS).
    pub kind: usize,
    /// Transposition of samples in semitones.
    pub semitones: f32,
    /// Where samples start, 0 to 1.
    pub start: f32,
    /// Samples start again at their end.
    pub looped: bool,
    /// Samples follow the played note; C4 plays them as recorded.
    pub key_tracking: bool,
    /// Linear gain.
    pub level: f32,
}

/// All settings of a sound.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Patch {
    /// Oscillators A and B.
    pub oscillators: [OscillatorSettings; OSCILLATOR_COUNT],
    /// Sub oscillator.
    pub sub: SubSettings,
    /// Noise source.
    pub noise: NoiseSettings,
    /// The envelope that shapes the volume of every note.
    pub amp_envelope: EnvelopeSettings,
    /// Linear output gain.
    pub master_gain: f32,
}
