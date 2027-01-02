//! What a sound consists of and every way to change it: the parameters, their ranges and
//! names, and the state that the interface and the audio thread share.

mod choices;
mod clip_store;
mod dice;
mod effect_params;
mod factory_presets;
mod formula;
mod instrument;
mod instrument_store;
mod matrix;
mod midi;
mod midi_knobs;
mod own_room;
mod own_sample;
mod own_store;
mod own_table;
mod params;
mod player_rules;
mod preset;
mod saved_json;
mod scope;
mod shared;
mod store;
mod table_tools;
mod value;

pub use choices::{shared_warps, Choice};
pub use clip_store::ClipStore;
pub use dice::{random_sound, vary, RANDOM_SOUNDS};
pub use factory_presets::{factory_presets, sound_from_text, FactoryPreset};
pub use formula::{Formula, Place, MAX_FORMULA};
pub use instrument::Instrument;
pub use instrument_store::{
    InstrumentChoice, InstrumentLoader, InstrumentSource, InstrumentStatus, InstrumentStore,
    LoadedInstrument,
};
pub use matrix::{source_key, source_name, Assignment, ModMatrix};
pub use midi::{MidiMessage, MidiSource};
pub use midi_knobs::MidiKnobs;
pub use own_room::{OwnRoom, RoomStore};
pub use own_sample::OwnSample;
pub use own_store::{OwnSamples, OwnSound, OwnStore, OwnTables, Ready};
pub use own_table::{draw_line, set_harmonic, smooth, LoadError, OwnTable, FRAME_LEN, MAX_FRAMES};
pub use params::{
    envelope_settings, patch, ArpParams, ClipParams, FilterParams, LfoParams, OscParam, Oscillator,
    ParamId, ParamSpec,
};
pub use player_rules::{PlayerRules, Touch};
pub use preset::{Fields, History, Preset, Snapshot};
pub use scope::{Scope, SCOPE_LEN};
pub use shared::{Keys, SharedState};
pub use store::{ParamAccess, ParamStore};
pub use table_tools::{FrameTool, Morph};
pub use value::{Curve, Format};
