//! What a sound consists of and every way to change it: the parameters, their ranges and
//! names, and the state that the interface and the audio thread share.

mod instrument;
mod params;
mod shared;
mod store;
mod value;

pub use instrument::Instrument;
pub use params::{patch, OscParam, Oscillator, ParamId, ParamSpec};
pub use shared::{Keys, SharedState};
pub use store::{ParamAccess, ParamStore};
pub use value::{Curve, Format};
