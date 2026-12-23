//! The user's own wavetables and samples, and their way to the audio thread.
//!
//! The interface or the DAW puts a sound in; it is made playable there and then handed over
//! through a triple buffer, where the newest state wins and nobody waits. The audio thread
//! never frees a sound: this side keeps every one until nobody else uses it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use base64::prelude::{Engine as _, BASE64_STANDARD};
use soundify_dsp::OSCILLATOR_COUNT;
use triple_buffer::{Input, Output, TripleBuffer};

use crate::own_sample::OwnSample;
use crate::own_table::OwnTable;

/// Why a saved sound cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LoadError {
    /// Broken or not such a sound at all.
    #[error("the saved sound is damaged")]
    Damaged,
    /// Written by a newer version.
    #[error("the saved sound needs a newer version of Soundify")]
    TooNew,
}

/// Something of the user's own that is saved inside DAW projects.
pub trait OwnSound: Sized + std::fmt::Debug {
    /// The form that the engine plays.
    type Playable: std::fmt::Debug + Send + Sync;

    /// Makes it playable. Slow and allocates.
    fn build(&self) -> Self::Playable;

    /// Text for DAW projects and presets.
    fn to_text(&self) -> String;

    /// Reads what [`OwnSound::to_text`] wrote.
    fn from_text(text: &str) -> Result<Self, LoadError>;
}

/// The own wavetables of both oscillators.
pub type OwnTables = OwnSounds<OwnTable, OSCILLATOR_COUNT>;
/// The own sample of the noise source.
pub type OwnSampleSpace = OwnSounds<OwnSample, 1>;

type Playables<T, const N: usize> = [Option<Arc<<T as OwnSound>::Playable>>; N];

/// Samples are saved as 16-bit numbers.
const FULL_SCALE: f32 = 32_767.0;

/// Samples from -1 to 1 as text.
pub(crate) fn encode<'a>(samples: impl Iterator<Item = &'a f32>) -> String {
    let bytes: Vec<u8> = samples
        .flat_map(|s| ((s * FULL_SCALE).round() as i16).to_le_bytes())
        .collect();
    BASE64_STANDARD.encode(bytes)
}

/// Reads what [`encode`] wrote.
pub(crate) fn decode(text: &str) -> Option<Vec<f32>> {
    let bytes = BASE64_STANDARD.decode(text).ok()?;
    let samples = bytes
        .chunks_exact(2)
        .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / FULL_SCALE)
        .map(|s| s.max(-1.0));
    bytes.len().is_multiple_of(2).then(|| samples.collect())
}

/// Places for `N` own sounds. Contains a lock, so the audio thread must not touch it; it
/// reads from the end that [`OwnSounds::connect`] returns.
#[derive(Debug)]
pub struct OwnSounds<T: OwnSound, const N: usize>(Mutex<State<T, N>>);

#[derive(Debug)]
struct State<T: OwnSound, const N: usize> {
    sounds: [Option<Arc<T>>; N],
    playable: Playables<T, N>,
    /// Saved sounds that this version cannot read, as they were. Saving writes them again.
    unreadable: [Option<(String, LoadError)>; N],
    /// Way to the audio thread, once there is one.
    audio: Option<Input<Playables<T, N>>>,
    /// Every sound that the audio thread may still hold.
    kept: Vec<Arc<T::Playable>>,
}

impl<T: OwnSound, const N: usize> Default for OwnSounds<T, N> {
    fn default() -> Self {
        Self(Mutex::new(State {
            sounds: [const { None }; N],
            playable: [const { None }; N],
            unreadable: [const { None }; N],
            audio: None,
            kept: Vec::new(),
        }))
    }
}

impl<T: OwnSound, const N: usize> OwnSounds<T, N> {
    fn state(&self) -> MutexGuard<'_, State<T, N>> {
        // Every change is complete in itself, so a panic elsewhere leaves nothing half done.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The own sound at place `which`.
    pub fn get(&self, which: usize) -> Option<Arc<T>> {
        self.state().sounds.get(which)?.clone()
    }

    /// The playable form of all.
    pub fn playable(&self) -> Playables<T, N> {
        self.state().playable.clone()
    }

    /// Replaces or removes the own sound at place `which`. Making it playable takes
    /// some milliseconds.
    pub fn set(&self, which: usize, sound: Option<Arc<T>>) {
        if which >= N {
            return;
        }
        let playable = sound.as_ref().map(|s| Arc::new(s.build()));
        let mut state = self.state();
        state.kept.extend(playable.clone());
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

    /// The sound at place `which` as text for a DAW project.
    pub fn save(&self, which: usize) -> Option<String> {
        if let Some((text, _)) = self.state().unreadable.get(which)? {
            return Some(text.clone());
        }
        Some(self.get(which)?.to_text())
    }

    /// Takes over what [`OwnSounds::save`] gave, or nothing. A text that cannot be read is
    /// kept until the user makes a new one, so that saving does not destroy it.
    pub fn load(&self, which: usize, text: Option<&str>) -> Result<(), LoadError> {
        let (sound, problem) = match text.map(T::from_text) {
            Some(Err(problem)) => (None, Some(problem)),
            Some(Ok(sound)) => (Some(Arc::new(sound)), None),
            None => (None, None),
        };
        self.set(which, sound);
        let (Some(problem), Some(text)) = (problem, text) else {
            return Ok(());
        };
        if let Some(unreadable) = self.state().unreadable.get_mut(which) {
            *unreadable = Some((text.to_owned(), problem));
        }
        Err(problem)
    }

    /// Why the saved sound at place `which` is missing, if it could not be read.
    pub fn problem(&self, which: usize) -> Option<LoadError> {
        let state = self.state();
        state.unreadable.get(which)?.as_ref().map(|(_, e)| *e)
    }

    /// Opens the way to a new audio thread and closes the one before. The end already holds
    /// the current sounds.
    pub(crate) fn connect(&self) -> Output<Playables<T, N>> {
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
