//! What the user gives the oscillators, own wavetables and recordings, and its way to the
//! audio thread.
//!
//! The interface or the DAW puts something in; it is made playable there and then handed over
//! through a triple buffer, where the newest state wins and nobody waits. The audio thread
//! never frees anything: this side keeps every one until nobody else uses it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use soundify_dsp::{Sample, Wavetable, OSCILLATOR_COUNT};
use triple_buffer::{Input, Output, TripleBuffer};

use crate::own_sample::OwnSample;
use crate::own_table::{LoadError, OwnTable};

/// Something the user made or imported for an oscillator.
pub trait OwnSound: Clone {
    /// What the engine plays.
    type Playable: Send + Sync;
    /// Makes it playable. Slow.
    fn build(&self) -> Self::Playable;
    /// Text for a DAW project.
    fn to_text(&self) -> String;
    /// Reads such a text.
    fn from_text(text: &str) -> Result<Self, LoadError>;
}

impl OwnSound for OwnTable {
    type Playable = Wavetable;
    fn build(&self) -> Wavetable {
        self.build()
    }
    fn to_text(&self) -> String {
        self.to_text()
    }
    fn from_text(text: &str) -> Result<Self, LoadError> {
        Self::from_text(text)
    }
}

impl OwnSound for OwnSample {
    type Playable = Sample;
    fn build(&self) -> Sample {
        self.build()
    }
    fn to_text(&self) -> String {
        self.to_text()
    }
    fn from_text(text: &str) -> Result<Self, LoadError> {
        Self::from_text(text)
    }
}

/// An own sound that has already been made playable, on any thread.
pub struct Ready<T: OwnSound> {
    sound: Arc<T>,
    playable: Arc<T::Playable>,
}

impl<T: OwnSound> Ready<T> {
    /// Makes `sound` playable. Slow.
    pub fn new(sound: Arc<T>) -> Self {
        let playable = Arc::new(sound.build());
        Self { sound, playable }
    }
}

impl<T: OwnSound> std::fmt::Debug for Ready<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ready").finish_non_exhaustive()
    }
}

/// The own wavetables.
pub type OwnTables = OwnStore<OwnTable>;
/// The recordings.
pub type OwnSamples = OwnStore<OwnSample>;

/// The playable form for every oscillator.
type Playable<T> = [Option<Arc<<T as OwnSound>::Playable>>; OSCILLATOR_COUNT];

/// One own sound for every oscillator. Contains a lock, so the audio thread must not touch
/// it; it reads from the end that [`OwnStore::connect`] returns.
pub struct OwnStore<T: OwnSound>(Mutex<State<T>>);

struct State<T: OwnSound> {
    sounds: [Option<Arc<T>>; OSCILLATOR_COUNT],
    playable: Playable<T>,
    /// Saved ones that this version cannot read, as they were. Saving writes them again.
    unreadable: [Option<(String, LoadError)>; OSCILLATOR_COUNT],
    /// Way to the audio thread, once there is one.
    audio: Option<Input<Playable<T>>>,
    /// Every one that the audio thread may still hold.
    kept: Vec<Arc<T::Playable>>,
    revision: u64,
}

impl<T: OwnSound> Default for OwnStore<T> {
    fn default() -> Self {
        Self(Mutex::new(State {
            sounds: Default::default(),
            playable: Default::default(),
            unreadable: Default::default(),
            audio: None,
            kept: Vec::new(),
            revision: 0,
        }))
    }
}

impl<T: OwnSound> std::fmt::Debug for OwnStore<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnStore").finish_non_exhaustive()
    }
}

impl<T: OwnSound> OwnStore<T> {
    fn state(&self) -> MutexGuard<'_, State<T>> {
        // Every change is complete in itself, so a panic elsewhere leaves nothing half done.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts the changes, so that others notice them.
    pub(crate) fn revision(&self) -> u64 {
        self.state().revision
    }

    /// The own sound of oscillator `which`.
    pub fn get(&self, which: usize) -> Option<Arc<T>> {
        self.state().sounds.get(which)?.clone()
    }

    /// The playable form of all sounds.
    pub fn playable(&self) -> Playable<T> {
        self.state().playable.clone()
    }

    /// Replaces or removes the own sound of oscillator `which`. Making it playable takes
    /// some time.
    pub fn set(&self, which: usize, sound: Option<Arc<T>>) {
        self.set_ready(which, sound.map(Ready::new));
    }

    /// The same without the waiting.
    pub fn set_ready(&self, which: usize, ready: Option<Ready<T>>) {
        if which >= OSCILLATOR_COUNT {
            return;
        }
        let (sound, playable) = ready.map(|r| (r.sound, r.playable)).unzip();
        let mut state = self.state();
        state.revision += 1;
        // Every one only once, or they would keep each other.
        let new = playable
            .iter()
            .filter(|p| !state.kept.iter().any(|k| Arc::ptr_eq(k, p)));
        let new: Vec<_> = new.cloned().collect();
        state.kept.extend(new);
        state.sounds[which] = sound;
        state.unreadable[which] = None;
        state.playable[which] = playable;
        let newest = state.playable.clone();
        if let Some(audio) = &mut state.audio {
            audio.write(newest);
        }
        // Only this list knows them any more: nobody can get at them again.
        state.kept.retain(|t| Arc::strong_count(t) > 1);
    }

    /// Takes over the sounds of another store without computing them again.
    pub fn copy_from(&self, other: &Self) {
        let (sounds, playable, unreadable) = {
            let other = other.state();
            (
                other.sounds.clone(),
                other.playable.clone(),
                other.unreadable.clone(),
            )
        };
        for (which, both) in sounds.into_iter().zip(playable).enumerate() {
            let ready = both.0.zip(both.1);
            self.set_ready(
                which,
                ready.map(|(sound, playable)| Ready { sound, playable }),
            );
        }
        self.state().unreadable = unreadable;
    }

    /// The sound of oscillator `which` as text for a DAW project.
    pub fn save(&self, which: usize) -> Option<String> {
        if let Some((text, _)) = self.state().unreadable.get(which)? {
            return Some(text.clone());
        }
        Some(self.get(which)?.to_text())
    }

    /// Takes over what [`OwnStore::save`] gave, or nothing. A text that cannot be read is
    /// kept until the user chooses a new one, so that saving does not destroy it.
    pub fn load(&self, which: usize, text: Option<&str>) -> Result<(), LoadError> {
        let sound = text.map(T::from_text).transpose();
        self.set(which, sound.as_ref().ok().cloned().flatten().map(Arc::new));
        let (Err(problem), Some(text)) = (sound, text) else {
            return Ok(());
        };
        if let Some(unreadable) = self.state().unreadable.get_mut(which) {
            *unreadable = Some((text.to_owned(), problem));
        }
        Err(problem)
    }

    /// Why the saved sound of oscillator `which` is missing, if it could not be read.
    pub fn problem(&self, which: usize) -> Option<LoadError> {
        let state = self.state();
        state.unreadable.get(which)?.as_ref().map(|(_, e)| *e)
    }

    /// Opens the way to a new audio thread and closes the one before. The end already holds
    /// the current sounds.
    pub(crate) fn connect(&self) -> Output<Playable<T>> {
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
