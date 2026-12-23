//! The own wavetables of both oscillators, and their way to the audio thread.
//!
//! The interface or the DAW puts a table in; it is made playable there and then handed over
//! through a triple buffer, where the newest state wins and nobody waits. The audio thread
//! never frees a table: this side keeps every one until nobody else uses it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use soundify_dsp::{OwnWavetables, Wavetable, OSCILLATOR_COUNT};
use triple_buffer::{Input, Output, TripleBuffer};

use crate::own_table::OwnTable;

/// The own wavetables. Contains a lock, so the audio thread must not touch it; it reads
/// from the end that [`OwnTables::connect`] returns.
#[derive(Debug, Default)]
pub struct OwnTables(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    tables: [Option<Arc<OwnTable>>; OSCILLATOR_COUNT],
    playable: OwnWavetables,
    /// Way to the audio thread, once there is one.
    audio: Option<Input<OwnWavetables>>,
    /// Every table that the audio thread may still hold.
    kept: Vec<Arc<Wavetable>>,
}

impl OwnTables {
    fn state(&self) -> MutexGuard<'_, State> {
        // Every change is complete in itself, so a panic elsewhere leaves nothing half done.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The own table of oscillator `which`.
    pub fn get(&self, which: usize) -> Option<Arc<OwnTable>> {
        self.state().tables.get(which)?.clone()
    }

    /// The playable form of all tables.
    pub fn playable(&self) -> OwnWavetables {
        self.state().playable.clone()
    }

    /// Replaces or removes the own table of oscillator `which`. Making it playable takes
    /// some milliseconds.
    pub fn set(&self, which: usize, table: Option<Arc<OwnTable>>) {
        if which >= OSCILLATOR_COUNT {
            return;
        }
        let playable = table.as_ref().map(|t| Arc::new(t.build()));
        let mut state = self.state();
        state.kept.extend(playable.clone());
        state.tables[which] = table;
        state.playable[which] = playable;
        let newest = state.playable.clone();
        if let Some(audio) = &mut state.audio {
            audio.write(newest);
        }
        // Only this list knows them any more: nobody can get at them again.
        state.kept.retain(|t| Arc::strong_count(t) > 1);
    }

    /// Opens the way to a new audio thread and closes the one before. The end already holds
    /// the current tables.
    pub(crate) fn connect(&self) -> Output<OwnWavetables> {
        let mut state = self.state();
        let (input, output) = TripleBuffer::new(&state.playable).split();
        state.audio = Some(input);
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Option<Arc<OwnTable>> {
        Some(Arc::new(OwnTable::new("a", &[vec![0.5, -0.5]])))
    }

    #[test]
    fn the_audio_thread_gets_the_newest_state() {
        let tables = OwnTables::default();
        tables.set(0, table());
        let mut audio = tables.connect();
        assert!(audio.read()[0].is_some(), "also what was there before");
        for _ in 0..10 {
            tables.set(1, table());
        }
        let newest = tables.playable()[1].clone().unwrap();
        assert!(Arc::ptr_eq(audio.read()[1].as_ref().unwrap(), &newest));
        tables.set(0, None);
        assert!(audio.read()[0].is_none());
        tables.set(7, table());
    }

    #[test]
    fn tables_in_use_are_kept_and_others_freed() {
        let tables = OwnTables::default();
        let mut audio = tables.connect();
        tables.set(0, table());
        let in_use = audio.read()[0].clone().unwrap();
        for _ in 0..20 {
            tables.set(0, table());
            audio.update();
        }
        assert!(
            Arc::strong_count(&in_use) > 1,
            "the audio thread is not the last"
        );
        let kept = tables.state().kept.len();
        assert!(kept < 6, "{kept} tables kept");
        drop(in_use);
        tables.set(0, None);
        assert!(tables.state().kept.len() < kept);
    }
}
