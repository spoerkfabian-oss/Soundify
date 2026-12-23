//! Sound engine of Soundify. It knows nothing about parameters, files, audio devices or
//! windows: it turns notes and a [`Patch`] into samples.
//!
//! Everything reachable from [`Engine::process`] runs on the audio thread and follows the
//! real-time rules in `CLAUDE.md`.

mod engine;
mod envelope;
mod exchange;
mod factory;
mod factory_samples;
mod fm;
mod halfband;
mod noise;
mod oscillator;
mod patch;
mod sample;
mod self_test;
mod smoothing;
mod tables;
mod voice;
mod warp;
mod wavetable;

pub use engine::{Engine, MAX_VOICES};
pub use envelope::EnvelopeSettings;
pub use factory::{factory_library, FACTORY_NAMES};
pub use factory_samples::{factory_samples, FACTORY_SAMPLES};
pub use noise::NOISE_KINDS;
pub use oscillator::MAX_UNISON;
pub use patch::{
    NoiseSettings, NoiseSound, OscillatorSettings, Patch, SubSettings, OSCILLATOR_COUNT, SUB_SHAPES,
};
pub use sample::{OwnSampleSlot, Sample};
pub use self_test::SELF_TEST_SECONDS;
pub use tables::{OwnWavetables, Tables};
pub use warp::{draw_oscillator, WarpMode, WARP_MODES};
pub use wavetable::{cycle_of, spectrum_of, Spectrum, Wavetable};

/// The longest stretch rendered with one set of control values. Knob movements reach the
/// sound in steps of this many samples, with ramps in between.
pub(crate) const CONTROL_BLOCK: usize = 32;
