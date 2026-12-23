//! What a sound consists of and every way to change it: the parameters, their ranges and
//! names, and the state that the interface and the audio thread share.

mod instrument;
mod midi;
mod own_sample;
mod own_sounds;
mod own_table;
mod params;
mod shared;
mod store;
mod value;

pub use instrument::Instrument;
pub use midi::MidiState;
pub use own_sample::{OwnSample, MAX_SAMPLE_LEN};
pub use own_sounds::{LoadError, OwnSampleSpace, OwnSound, OwnSounds, OwnTables};
pub use own_table::{draw_line, set_harmonic, smooth, OwnTable, FRAME_LEN, MAX_FRAMES};
pub use params::{patch, OscParam, Oscillator, ParamId, ParamSpec};
pub use shared::{Keys, SharedState};
pub use store::{ParamAccess, ParamStore};
pub use value::{Curve, Format};
