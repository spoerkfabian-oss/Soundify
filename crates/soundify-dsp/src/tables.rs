//! All wavetables an oscillator can play: the built-in ones, and one of the user's own per
//! oscillator that can be exchanged while notes sound.

use std::sync::Arc;

use crate::multisample::Multisample;
use crate::patch::{OscillatorSettings, OSCILLATOR_COUNT};
use crate::sample::Sample;
use crate::wavetable::Wavetable;

/// The own wavetable of every oscillator, if it has one.
pub type OwnWavetables = [Option<Arc<Wavetable>>; OSCILLATOR_COUNT];

/// The recording of every oscillator, if it has one.
pub type OwnSamples = [Option<Arc<Sample>>; OSCILLATOR_COUNT];

/// The instrument of every oscillator, if it has one.
pub type OwnInstruments = [Option<Arc<Multisample>>; OSCILLATOR_COUNT];

/// What the user gave the oscillators, as far as it is known.
#[derive(Debug, Clone, Copy, Default)]
pub struct OwnSounds<'a> {
    /// Own wavetables.
    pub tables: Option<&'a OwnWavetables>,
    /// Recordings.
    pub samples: Option<&'a OwnSamples>,
    /// Instruments.
    pub instruments: Option<&'a OwnInstruments>,
}

/// Names a recording or an instrument in [`Tables`]; the revision as in [`TableRef`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SampleRef {
    which: usize,
    revision: u32,
}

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
    samples: [Exchangeable<Sample>; OSCILLATOR_COUNT],
    instruments: [Exchangeable<Multisample>; OSCILLATOR_COUNT],
}

/// The own table of one oscillator and the one before it, taking turns.
#[derive(Debug, Clone)]
struct Exchangeable<T> {
    tables: [Option<Arc<T>>; 2],
    revision: u32,
}

impl<T> Default for Exchangeable<T> {
    fn default() -> Self {
        Self {
            tables: [None, None],
            revision: 0,
        }
    }
}

impl<T> Exchangeable<T> {
    fn at(&self, revision: u32) -> Option<&Arc<T>> {
        self.tables[(revision % 2) as usize].as_ref()
    }
}

fn exchange<T>(
    all: &mut [Exchangeable<T>; OSCILLATOR_COUNT],
    new: &[Option<Arc<T>>; OSCILLATOR_COUNT],
) -> bool {
    let mut changed = false;
    for (own, new) in all.iter_mut().zip(new) {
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

impl Tables {
    /// Only the built-in tables.
    pub fn new(library: Arc<[Wavetable]>) -> Self {
        Self {
            library,
            own: Default::default(),
            samples: Default::default(),
            instruments: Default::default(),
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
        exchange(&mut self.own, tables)
    }

    /// The same for the recordings.
    pub fn set_samples(&mut self, samples: &OwnSamples) -> bool {
        exchange(&mut self.samples, samples)
    }

    /// The same for the instruments.
    pub fn set_instruments(&mut self, instruments: &OwnInstruments) -> bool {
        exchange(&mut self.instruments, instruments)
    }

    /// The instrument that oscillator `which` has now.
    pub(crate) fn newest_instrument(&self, which: usize) -> SampleRef {
        let revision = self.instruments.get(which).map_or(0, |s| s.revision);
        SampleRef { which, revision }
    }

    pub(crate) fn instrument(&self, s: SampleRef) -> Option<&Multisample> {
        self.instruments.get(s.which)?.at(s.revision).map(|i| &**i)
    }

    /// The recording that oscillator `which` has now.
    pub(crate) fn newest_sample(&self, which: usize) -> SampleRef {
        let revision = self.samples.get(which).map_or(0, |s| s.revision);
        SampleRef { which, revision }
    }

    pub(crate) fn sample(&self, s: SampleRef) -> Option<&Sample> {
        self.samples.get(s.which)?.at(s.revision).map(|s| &**s)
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
