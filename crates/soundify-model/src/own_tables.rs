//! The own wavetables of both oscillators, and their way to the audio thread.
//!
//! The interface or the DAW puts a table in; it is made playable there and then handed over
//! through a triple buffer, where the newest state wins and nobody waits. The audio thread
//! never frees a table: this side keeps every one until nobody else uses it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use soundify_dsp::{OwnWavetables, Wavetable, OSCILLATOR_COUNT};
use triple_buffer::{Input, Output, TripleBuffer};

use crate::own_table::{LoadError, OwnTable};

/// The own wavetables. Contains a lock, so the audio thread must not touch it; it reads
/// from the end that [`OwnTables::connect`] returns.
#[derive(Debug, Default)]
pub struct OwnTables(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    tables: [Option<Arc<OwnTable>>; OSCILLATOR_COUNT],
    playable: OwnWavetables,
    /// Saved tables that this version cannot read, as they were. Saving writes them again.
    unreadable: [Option<(String, LoadError)>; OSCILLATOR_COUNT],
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
        state.unreadable[which] = None;
        state.playable[which] = playable;
        let newest = state.playable.clone();
        if let Some(audio) = &mut state.audio {
            audio.write(newest);
        }
        // Only this list knows them any more: nobody can get at them again.
        state.kept.retain(|t| Arc::strong_count(t) > 1);
    }

    /// The table of oscillator `which` as text for a DAW project.
    pub fn save(&self, which: usize) -> Option<String> {
        if let Some((text, _)) = self.state().unreadable.get(which)? {
            return Some(text.clone());
        }
        Some(self.get(which)?.to_text())
    }

    /// Takes over what [`OwnTables::save`] gave, or nothing. A text that cannot be read is
    /// kept until the user makes a new table, so that saving does not destroy it.
    pub fn load(&self, which: usize, text: Option<&str>) -> Result<(), LoadError> {
        let table = text.map(OwnTable::from_text).transpose();
        self.set(which, table.as_ref().ok().cloned().flatten().map(Arc::new));
        let (Err(problem), Some(text)) = (table, text) else {
            return Ok(());
        };
        if let Some(unreadable) = self.state().unreadable.get_mut(which) {
            *unreadable = Some((text.to_owned(), problem));
        }
        Err(problem)
    }

    /// Why the saved table of oscillator `which` is missing, if it could not be read.
    pub fn problem(&self, which: usize) -> Option<LoadError> {
        let state = self.state();
        state.unreadable.get(which)?.as_ref().map(|(_, e)| *e)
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
    fn an_unreadable_table_is_saved_again_until_there_is_a_new_one() {
        let tables = OwnTables::default();
        tables.set(0, table());
        let newer = r#"{"format":2,"more":[]}"#;
        assert_eq!(tables.load(0, Some(newer)), Err(LoadError::TooNew));
        assert!(tables.get(0).is_none());
        assert_eq!(tables.problem(0), Some(LoadError::TooNew));
        assert_eq!(tables.save(0).as_deref(), Some(newer));
        tables.set(0, table());
        assert_eq!(tables.problem(0), None);
        let text = tables.save(0).unwrap();
        assert_ne!(text, newer);
        assert_eq!(tables.load(1, Some(&text)), Ok(()));
        assert_eq!(tables.get(1), OwnTable::from_text(&text).ok().map(Arc::new));
        assert_eq!(tables.load(1, None), Ok(()));
        assert_eq!(tables.save(1), None);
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
