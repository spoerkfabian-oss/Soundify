//! Sound engine of Soundify. It knows nothing about parameters, files, audio devices or
//! windows: it turns notes and a [`Patch`] into samples.
//!
//! Everything reachable from [`Engine::process`] runs on the audio thread and follows the
//! real-time rules in `CLAUDE.md`.

mod arpeggiator;
mod buses;
mod controls;
mod effects;
mod engine;
mod envelope;
mod factory;
mod filter;
mod filter_kinds;
mod fm;
mod halfband;
mod lfo;
mod modulation;
mod more_tables;
mod multisample;
mod noise;
mod oscillator;
mod partials;
mod patch;
mod pitch;
mod room;
mod sample;
mod sampler;
mod self_test;
mod sequencer;
mod smoothing;
mod spectral;
mod tables;
mod voice;
mod voicing;
mod warp;
mod wavetable;
mod zone_player;

pub use arpeggiator::{ArpSettings, ARP_MODES, ARP_STEPS};
pub use buses::{SideChain, SplitSettings, CHAINS, CHAIN_NAMES, SIDE_CHAINS, SPLIT_MODES};
pub use effects::{
    effect_order, BandSettings, ChorusSettings, CompressorSettings, ConvolverSettings,
    DelaySettings, DistortionSettings, EffectSettings, EqualizerSettings, FlangerSettings,
    HyperSettings, PhaserSettings, ReverbSettings, ShifterSettings, Speed, UtilitySettings,
    BAND_TYPES, DELAY_MODES, DISTORTION_TYPES, EFFECTS, EFFECT_NAMES, MAX_COPIES, REVERB_TYPES,
    SHIFTER_MODES,
};
pub use engine::{Engine, MAX_VOICES};
pub use envelope::EnvelopeSettings;
pub use factory::{factory_library, FACTORY_NAMES};
pub use filter::{filter_gain, filter_morphs, FILTER_TYPES};
pub use modulation::{
    LfoKind, LfoMode, LfoPoint, LfoRate, LfoSettings, LfoShape, ModSource, Modulation,
    ModulationState, Part, Route, Transport, EXTRA_ENVELOPES, LFO_COUNT, LFO_KINDS, LFO_SHAPES,
    MACRO_COUNT, MAX_LFO_POINTS, MAX_ROUTES,
};
pub use multisample::{Multisample, Recording, Zone, MAX_ZONES};
pub use noise::NOISE_KINDS;
pub use oscillator::MAX_UNISON;
pub use patch::{
    FilterSettings, NoiseSettings, OscillatorSettings, Patch, SubSettings, FILTER_COUNT,
    FILTER_SOURCES, OSCILLATOR_COUNT, OSCILLATOR_KINDS, OUTPUTS, SUB_SHAPES,
};
pub use room::{built_in_room, Room, MAX_ROOM_SECONDS, ROOM_NAMES};
pub use sample::{Sample, MAX_SAMPLE_SECONDS};
pub use sampler::{SampleSettings, LOOP_MODES};
pub use self_test::SELF_TEST_SECONDS;
pub use sequencer::{
    Clip, ClipNote, ClipSettings, CLIP_COUNT, CLIP_SPEEDS, CLIP_STARTS, MAX_CLIP_BEATS,
    MAX_CLIP_NOTES, MIN_NOTE_BEATS,
};
pub use tables::{OwnInstruments, OwnSamples, OwnSounds, OwnWavetables, Tables};
pub use voicing::VoicingSettings;
pub use warp::{draw_oscillator, WarpMode, WARP_MODES};
pub use wavetable::{cycle_of, spectrum_of, Spectrum, Wavetable};

/// The longest stretch rendered with one set of control values. Knob movements reach the
/// sound in steps of this many samples, with ramps in between.
pub(crate) const CONTROL_BLOCK: usize = 32;
