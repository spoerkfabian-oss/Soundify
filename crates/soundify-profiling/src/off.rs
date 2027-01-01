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

/// Does nothing.
#[inline]
pub fn register_thread(_name: &str) {}

/// A thread that is not recorded.
#[derive(Debug)]
pub struct ThreadToken;

impl ThreadToken {
    /// Does nothing.
    #[inline]
    pub fn enter(&mut self) -> impl Sized + '_ {}
}

/// Does nothing.
#[inline]
pub fn prepare_thread(_name: &str) -> ThreadToken {
    ThreadToken
}
