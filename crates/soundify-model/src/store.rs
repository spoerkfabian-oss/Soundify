//! Access to the current knob positions.

use std::sync::atomic::{AtomicU32, Ordering};

use crate::params::ParamId;

/// How the interface reads and changes parameters. The app and the plugin keep them in
/// different places, but every change goes through here.
pub trait ParamAccess {
    /// Current knob position.
    fn get(&self, id: ParamId) -> f32;
    /// A knob movement starts (a DAW groups it into one undo step).
    fn begin(&self, id: ParamId);
    /// Moves the knob. Only between `begin` and `end`.
    fn set(&self, id: ParamId, position: f32);
    /// The knob movement ends.
    fn end(&self, id: ParamId);

    /// A complete movement in one go.
    fn change(&self, id: ParamId, position: f32) {
        self.begin(id);
        self.set(id, position);
        self.end(id);
    }
}

/// The knob positions of the app, readable by the audio thread at any time.
#[derive(Debug)]
pub struct ParamStore {
    /// `f32` bits.
    positions: [AtomicU32; ParamId::COUNT],
}

impl Default for ParamStore {
    /// All parameters at their defaults.
    fn default() -> Self {
        let store = Self {
            positions: [const { AtomicU32::new(0) }; ParamId::COUNT],
        };
        for id in ParamId::all() {
            store.set(id, id.spec().default);
        }
        store
    }
}

impl ParamAccess for ParamStore {
    fn get(&self, id: ParamId) -> f32 {
        f32::from_bits(self.positions[id.index()].load(Ordering::Relaxed))
    }

    fn begin(&self, _id: ParamId) {}

    fn set(&self, id: ParamId, position: f32) {
        let bits = position.clamp(0.0, 1.0).to_bits();
        self.positions[id.index()].store(bits, Ordering::Relaxed);
    }

    fn end(&self, _id: ParamId) {}
}
