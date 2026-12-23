//! The settings of a sound, as plain values the engine reads.

use crate::envelope::EnvelopeSettings;

/// Number of wavetable oscillators (A and B).
pub const OSCILLATOR_COUNT: usize = 2;

/// Settings of one wavetable oscillator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OscillatorSettings {
    /// Off means silent and free of cost.
    pub enabled: bool,
    /// Index into the wavetable library.
    pub table: usize,
    /// Wavetable position, 0 (first frame) to 1 (last frame).
    pub position: f32,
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

/// All settings of a sound.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Patch {
    /// Oscillators A and B.
    pub oscillators: [OscillatorSettings; OSCILLATOR_COUNT],
    /// The envelope that shapes the volume of every note.
    pub amp_envelope: EnvelopeSettings,
    /// Linear output gain.
    pub master_gain: f32,
}
