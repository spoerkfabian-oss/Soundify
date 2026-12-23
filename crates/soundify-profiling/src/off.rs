//! The same names as with the feature `on`, without any effect.

/// Would measure from here to the end of the surrounding block.
#[macro_export]
macro_rules! zone {
    ($name:expr) => {};
}

/// Would mark the end of one round of work that repeats, such as a window picture.
#[macro_export]
macro_rules! frame_mark {
    ($name:expr) => {};
}

/// Would record a number that changes over time.
#[macro_export]
macro_rules! counter {
    ($name:expr, $value:expr) => {};
}

/// A recording, which cannot be started in this build.
#[derive(Debug)]
pub struct Recording;

impl Recording {
    /// Always fails and says which build can record.
    pub fn start(_target: &str) -> Result<Self, String> {
        Err("this build cannot record; use: \
             cargo run --release -p soundify-app --features profiling -- --profile live"
            .to_owned())
    }

    /// Does nothing.
    pub fn finish(self) -> Result<(), String> {
        Ok(())
    }
}

/// Does nothing.
#[inline]
pub fn register_thread(_name: &str) {}
