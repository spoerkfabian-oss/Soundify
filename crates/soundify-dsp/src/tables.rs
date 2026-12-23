//! All wavetables an oscillator can play: the built-in ones, and one of the user's own per
//! oscillator that can be exchanged while notes sound.

use std::sync::Arc;

use crate::exchange::Exchangeable;
use crate::patch::{OscillatorSettings, OSCILLATOR_COUNT};
use crate::wavetable::Wavetable;

/// The own wavetable of every oscillator, if it has one.
pub type OwnWavetables = [Option<Arc<Wavetable>>; OSCILLATOR_COUNT];

/// Names a wavetable in [`Tables`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TableRef {
    /// Place in the library of built-in tables.
    BuiltIn(usize),
    /// The own table of an oscillator. The revision counts its exchanges, so a new table is
    /// noticed as a change.
    Own { which: usize, revision: u32 },
}

/// Built-in and own wavetables.
#[derive(Debug, Clone)]
pub struct Tables {
    library: Arc<[Wavetable]>,
    own: [Exchangeable<Wavetable>; OSCILLATOR_COUNT],
}

impl Tables {
    /// Only the built-in tables.
    pub fn new(library: Arc<[Wavetable]>) -> Self {
        Self {
            library,
            own: Default::default(),
        }
    }

    /// The built-in tables.
    pub fn library(&self) -> &[Wavetable] {
        &self.library
    }

    /// Exchanges the own tables of all oscillators. Returns false if they are the same as
    /// before. The ones before stay readable until the next exchange. Real-time safe if
    /// somebody else also holds the tables: dropping the last reference would free memory.
    pub fn set_own(&mut self, tables: &OwnWavetables) -> bool {
        let mut changed = false;
        for (own, new) in self.own.iter_mut().zip(tables) {
            changed |= own.set(new);
        }
        changed
    }

    /// The table that oscillator `which` plays with these settings. Without an own table it
    /// is the built-in one.
    pub(crate) fn choose(&self, which: usize, s: &OscillatorSettings) -> TableRef {
        let own = self.own.get(which).filter(|_| s.own_table);
        match own.and_then(Exchangeable::newest) {
            Some(revision) => TableRef::Own { which, revision },
            None => TableRef::BuiltIn(s.table),
        }
    }

    pub(crate) fn get(&self, table: TableRef) -> Option<&Wavetable> {
        match table {
            TableRef::BuiltIn(index) => self.library.get(index),
            TableRef::Own { which, revision } => self.own.get(which)?.at(revision),
        }
    }
}
