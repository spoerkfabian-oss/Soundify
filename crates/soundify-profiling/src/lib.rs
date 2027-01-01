//! Measuring points for the profiler [Timesaver](https://github.com/spoerkfabian-oss/Timesaver).
//!
//! The app has the feature `on`: it records all the time, for Timesaver and
//! for the case of a crash, unless the user switches it off.
//! Without the feature the macros and functions are empty and the compiler removes them; so the
//! plugin, which runs inside other programs, contains nothing of this.
//!
//! Background jobs call [`register_thread`] first and mark their steps with [`zone!`]: a step that
//! is open at a crash shows what the app was doing. Reports with these names can leave the
//! computer, so they are fixed texts, never names of files, presets or people.
//!
//! [`zone!`], [`frame_mark!`], [`counter!`] and [`ThreadToken::enter`] are safe on the audio
//! thread: they never allocate, lock or wait. Everything else is for setup.

#[cfg(feature = "on")]
mod recording;
#[cfg(feature = "on")]
pub use recording::{prepare_thread, register_thread, Recording, ThreadToken};
#[cfg(feature = "on")]
pub use trace_client::{counter, frame_mark, set_program, zone};

#[cfg(not(feature = "on"))]
mod off;
#[cfg(not(feature = "on"))]
pub use off::{prepare_thread, register_thread, ThreadToken};
