//! Sounds of the user's own that can be exchanged while notes play them.

use std::sync::Arc;

/// The newest sound and the one before it, taking turns.
#[derive(Debug, Clone)]
pub struct Exchangeable<T> {
    slots: [Option<Arc<T>>; 2],
    revision: u32,
}

impl<T> Default for Exchangeable<T> {
    fn default() -> Self {
        Self {
            slots: [None, None],
            revision: 0,
        }
    }
}

impl<T> Exchangeable<T> {
    /// Counts the exchanges, so a new sound is noticed as a change. None without a sound.
    pub fn newest(&self) -> Option<u32> {
        self.at(self.revision).map(|_| self.revision)
    }

    /// The sound of the newest revision or of the one before.
    pub fn at(&self, revision: u32) -> Option<&T> {
        self.slots[(revision % 2) as usize].as_deref()
    }

    /// Puts another sound in and returns true, or false if it is there already. The one
    /// before stays readable until the next exchange. Real-time safe if somebody else also
    /// holds the sounds: dropping the last reference would free memory.
    pub fn set(&mut self, new: &Option<Arc<T>>) -> bool {
        let current = self.slots[(self.revision % 2) as usize].as_ref();
        if current.map(Arc::as_ptr) == new.as_ref().map(Arc::as_ptr) {
            return false;
        }
        self.revision = self.revision.wrapping_add(1);
        self.slots[(self.revision % 2) as usize].clone_from(new);
        true
    }
}
