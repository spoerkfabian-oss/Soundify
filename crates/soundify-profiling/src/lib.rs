//! Measuring points for the profiler [Timesaver](https://github.com/spoerkfabian-oss/Timesaver).
//!
//! Without the feature `on` the macros and functions are empty and the compiler removes them,
//! so released programs and the plugin contain nothing of this. With it, [`zone!`],
//! [`frame_mark!`] and [`counter!`] are still safe on the audio thread: they never allocate,
//! lock or wait. Only [`register_thread`] allocates, once per thread.

#[cfg(feature = "on")]
mod recording;
#[cfg(feature = "on")]
pub use recording::{register_thread, Recording};
#[cfg(feature = "on")]
pub use trace_client::{counter, frame_mark, zone};

#[cfg(not(feature = "on"))]
mod off;
#[cfg(not(feature = "on"))]
pub use off::{register_thread, Recording};
