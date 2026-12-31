//! The room of the convolver: a built-in one or a recording, as it is saved in DAW projects,
//! and its way to the audio thread.
//!
//! The same way as for own wavetables (see `own_store`), but a room is computed for one sample
//! rate, so it is prepared again when an engine with another one connects.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use soundify_dsp::{built_in_room, Room, MAX_ROOM_SECONDS, ROOM_NAMES};
use triple_buffer::{Input, Output, TripleBuffer};

use crate::own_sample::OwnSample;
use crate::own_table::LoadError;

/// Number of the format that [`OwnRoom::to_text`] writes.
const FORMAT: u64 = 1;
/// The room of a new sound. Sounds that never chose one have it: never change it.
const START_ROOM: usize = 3;
/// Before an engine has told its sample rate.
const USUAL_RATE: f32 = 48_000.0;

/// What a room is made of.
#[derive(Debug, Clone, PartialEq)]
pub enum OwnRoom {
    /// Index into [`ROOM_NAMES`].
    BuiltIn(usize),
    /// The answer of a real room to a clap.
    Recorded(OwnSample),
}

impl Default for OwnRoom {
    fn default() -> Self {
        Self::BuiltIn(START_ROOM)
    }
}

impl OwnRoom {
    /// A recording with `rate` samples per second; its first [`MAX_ROOM_SECONDS`] count.
    pub fn recorded(name: &str, rate: u32, mut frames: Vec<[f32; 2]>) -> Self {
        // Silence at the start is skipped later, so a little more is kept.
        frames.truncate((1.5 * MAX_ROOM_SECONDS * rate as f32) as usize);
        Self::Recorded(OwnSample::new(name, rate, frames))
    }

    /// Its name.
    pub fn name(&self) -> &str {
        match self {
            Self::BuiltIn(which) => ROOM_NAMES.get(*which).unwrap_or(&ROOM_NAMES[0]),
            Self::Recorded(sample) => sample.name(),
        }
    }

    /// The playable form. Slow.
    fn build(&self, sample_rate: f32) -> Room {
        match self {
            Self::BuiltIn(which) => {
                let answer = built_in_room(*which, sample_rate);
                Room::new(&answer, sample_rate, sample_rate)
            }
            Self::Recorded(s) => Room::new(s.frames(), s.rate() as f32, sample_rate),
        }
    }

    /// Text for a DAW project.
    fn to_text(&self) -> String {
        match self {
            Self::BuiltIn(_) => serde_json::json!({"format": FORMAT, "built_in": self.name()}),
            Self::Recorded(sample) => {
                serde_json::json!({"format": FORMAT, "recording": sample.to_text()})
            }
        }
        .to_string()
    }

    /// Reads what `to_text` wrote.
    fn from_text(text: &str) -> Result<Self, LoadError> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|_| LoadError::Damaged)?;
        if value["format"].as_u64().ok_or(LoadError::Damaged)? > FORMAT {
            return Err(LoadError::TooNew);
        }
        if let Some(name) = value["built_in"].as_str() {
            let which = ROOM_NAMES.iter().position(|n| *n == name);
            return which.map(Self::BuiltIn).ok_or(LoadError::TooNew);
        }
        let recording = value["recording"].as_str().ok_or(LoadError::Damaged)?;
        OwnSample::from_text(recording).map(Self::Recorded)
    }
}

/// What the audio thread gets.
type Playable = Option<Arc<Room>>;

/// The room in use. Contains a lock, so the audio thread must not touch it; it reads from the
/// end that `connect` returns.
#[derive(Default)]
pub struct RoomStore(Mutex<State>);

#[derive(Default)]
struct State {
    /// `None` until somebody chooses one.
    room: Option<Arc<OwnRoom>>,
    /// A saved one that this version cannot read, as it was. Saving writes it again.
    unreadable: Option<(String, LoadError)>,
    /// The sample rate of the engine, once there is one.
    rate: Option<f32>,
    playable: Playable,
    audio: Option<Input<Playable>>,
    /// Every one that the audio thread may still hold.
    kept: Vec<Arc<Room>>,
    revision: u64,
}

impl State {
    /// Hands the playable form of the room over.
    fn publish(&mut self, playable: Arc<Room>) {
        self.kept.push(playable.clone());
        self.playable = Some(playable.clone());
        if let Some(audio) = &mut self.audio {
            audio.write(Some(playable));
        }
        // Only this list knows them any more: nobody can get at them again.
        self.kept.retain(|r| Arc::strong_count(r) > 1);
    }

    fn build(&self) -> Arc<Room> {
        let rate = self.rate.unwrap_or(USUAL_RATE);
        let room = self.room.as_deref();
        Arc::new(room.unwrap_or(&OwnRoom::default()).build(rate))
    }
}

impl std::fmt::Debug for RoomStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomStore").finish_non_exhaustive()
    }
}

impl RoomStore {
    fn state(&self) -> MutexGuard<'_, State> {
        // Every change is complete in itself, so a panic elsewhere leaves nothing half done.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts the changes, so that others notice them.
    pub(crate) fn revision(&self) -> u64 {
        self.state().revision
    }

    /// The room in use.
    pub fn get(&self) -> Arc<OwnRoom> {
        self.state().room.clone().unwrap_or_default()
    }

    /// Chooses a room, or the one of a new sound. Takes some time to compute it.
    pub fn set(&self, room: Option<Arc<OwnRoom>>) {
        let mut state = self.state();
        state.unreadable = None;
        if state.room == room && state.playable.is_some() {
            return;
        }
        state.revision += 1;
        state.room = room;
        // Without an engine, `connect` will do it.
        if state.rate.is_some() {
            let playable = state.build();
            state.publish(playable);
        }
    }

    /// Takes over the room of another store.
    pub(crate) fn copy_from(&self, other: &Self) {
        let (room, unreadable) = {
            let other = other.state();
            (other.room.clone(), other.unreadable.clone())
        };
        self.set(room);
        self.state().unreadable = unreadable;
    }

    /// The room as text for a DAW project; nothing for the one of a new sound.
    pub fn save(&self) -> Option<String> {
        let state = self.state();
        if let Some((text, _)) = &state.unreadable {
            return Some(text.clone());
        }
        state.room.as_ref().map(|room| room.to_text())
    }

    /// Takes over what [`RoomStore::save`] gave. A text that cannot be read is kept until the
    /// user chooses a new room, so that saving does not destroy it.
    pub fn load(&self, text: Option<&str>) -> Result<(), LoadError> {
        let room = text.map(OwnRoom::from_text).transpose();
        self.set(room.as_ref().ok().cloned().flatten().map(Arc::new));
        let (Err(problem), Some(text)) = (room, text) else {
            return Ok(());
        };
        self.state().unreadable = Some((text.to_owned(), problem));
        Err(problem)
    }

    /// Why the saved room is missing, if it could not be read.
    pub fn problem(&self) -> Option<LoadError> {
        self.state().unreadable.as_ref().map(|(_, e)| *e)
    }

    /// Opens the way to a new audio thread with this sample rate and closes the one before.
    /// The end already holds the room.
    pub(crate) fn connect(&self, sample_rate: f32) -> Output<Playable> {
        let mut state = self.state();
        if state.rate != Some(sample_rate) || state.playable.is_none() {
            state.rate = Some(sample_rate);
            state.audio = None;
            let playable = state.build();
            state.publish(playable);
        }
        let (input, output) = TripleBuffer::new(&state.playable).split();
        state.audio = Some(input);
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rooms_survive_a_project() {
        let recorded = OwnRoom::recorded("Bath", 44_100, vec![[1.0, 0.0]; 9]);
        for room in [OwnRoom::BuiltIn(4), recorded] {
            let store = RoomStore::default();
            assert_eq!(store.save(), None);
            store.set(Some(Arc::new(room.clone())));
            let text = store.save().unwrap();
            let other = RoomStore::default();
            other.load(Some(&text)).unwrap();
            assert_eq!(*other.get(), room);
            other.load(None).unwrap();
            assert_eq!(*other.get(), OwnRoom::default());
        }
    }

    #[test]
    fn an_unreadable_room_is_kept_for_saving() {
        let store = RoomStore::default();
        let newer = r#"{"format":1,"built_in":"Moon"}"#;
        assert_eq!(store.load(Some(newer)), Err(LoadError::TooNew));
        assert_eq!(store.save().as_deref(), Some(newer));
        assert_eq!(store.problem(), Some(LoadError::TooNew));
        assert_eq!(store.load(Some("?")), Err(LoadError::Damaged));
        store.set(None);
        assert_eq!((store.save(), store.problem()), (None, None));
    }

    #[test]
    fn old_rooms_are_freed_here_and_only_when_the_audio_thread_let_them_go() {
        let store = RoomStore::default();
        let mut audio = store.connect(48_000.0);
        let playing = audio.read().clone();
        for which in [0, 8, 0, 8, 0, 8] {
            store.set(Some(Arc::new(OwnRoom::BuiltIn(which))));
        }
        let kept = |s: &RoomStore| s.state().kept.len();
        // The one that plays, and at most the three places of the triple buffer.
        assert!((2..=5).contains(&kept(&store)), "{}", kept(&store));
        assert!(Arc::strong_count(playing.as_ref().unwrap()) > 1);
        let newest = audio.read().clone();
        assert!(!Arc::ptr_eq(&newest.unwrap(), &playing.unwrap()));
    }
}
