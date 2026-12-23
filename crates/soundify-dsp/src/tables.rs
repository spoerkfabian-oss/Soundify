//! All wavetables an oscillator can play: the built-in ones, and one of the user's own per
//! oscillator that can be exchanged while notes sound.

use std::sync::Arc;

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
    own: [Exchangeable; OSCILLATOR_COUNT],
}

/// The own table of one oscillator and the one before it, taking turns.
#[derive(Debug, Clone, Default)]
struct Exchangeable {
    tables: [Option<Arc<Wavetable>>; 2],
    revision: u32,
}

impl Exchangeable {
    fn at(&self, revision: u32) -> Option<&Arc<Wavetable>> {
        self.tables[(revision % 2) as usize].as_ref()
    }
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
            let same = match (own.at(own.revision), new) {
                (Some(old), Some(new)) => Arc::ptr_eq(old, new),
                (None, None) => true,
                _ => false,
            };
            if !same {
                own.revision = own.revision.wrapping_add(1);
                own.tables[(own.revision % 2) as usize].clone_from(new);
                changed = true;
            }
        }
        changed
    }

    /// The table that oscillator `which` plays with these settings. Without an own table it
    /// is the built-in one.
    pub(crate) fn choose(&self, which: usize, s: &OscillatorSettings) -> TableRef {
        match self.own.get(which) {
            Some(own) if s.own_table && own.at(own.revision).is_some() => TableRef::Own {
                which,
                revision: own.revision,
            },
            _ => TableRef::BuiltIn(s.table),
        }
    }

    pub(crate) fn get(&self, table: TableRef) -> Option<&Wavetable> {
        match table {
            TableRef::BuiltIn(index) => self.library.get(index),
            TableRef::Own { which, revision } => self.own.get(which)?.at(revision).map(|t| &**t),
        }
    }
}
