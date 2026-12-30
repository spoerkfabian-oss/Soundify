//! The patterns of the sequencer, as they are saved in DAW projects, and their way to the
//! audio thread.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{json, Value};
use soundify_dsp::{Clip, ClipNote, CLIP_COUNT};
use triple_buffer::{Input, Output, TripleBuffer};

use crate::own_table::LoadError;

/// Number of the format that [`ClipStore::save`] writes.
const FORMAT: u64 = 1;

/// All patterns; `None` is one that nobody has touched.
pub(crate) type Clips = [Option<Arc<Clip>>; CLIP_COUNT];

/// The patterns of a sound. Contains a lock, so the audio thread must not touch it; it reads
/// from the end that `connect` returns.
#[derive(Debug, Default)]
pub struct ClipStore(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    clips: Clips,
    /// Saved ones that this version cannot read. Saving writes them again until the user
    /// changes something.
    unreadable: Option<(String, LoadError)>,
    /// How often a sound was loaded.
    loads: usize,
    audio: Option<Input<Clips>>,
    /// Every one that the audio thread may still hold, so that it never frees one.
    kept: Vec<Arc<Clip>>,
    revision: u64,
}

impl State {
    fn publish(&mut self) {
        self.revision += 1;
        for clip in self.clips.iter().flatten() {
            if !self.kept.iter().any(|k| Arc::ptr_eq(k, clip)) {
                self.kept.push(clip.clone());
            }
        }
        if let Some(audio) = &mut self.audio {
            audio.write(self.clips.clone());
        }
        // Only this list knows them any more: nobody can get at them again.
        self.kept.retain(|c| Arc::strong_count(c) > 1);
    }
}

impl ClipStore {
    fn state(&self) -> MutexGuard<'_, State> {
        // Every change is complete in itself, so a panic elsewhere leaves nothing half done.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts the changes, so that others notice them.
    pub(crate) fn revision(&self) -> u64 {
        self.state().revision
    }

    /// Takes over the patterns of another store.
    pub(crate) fn copy_from(&self, other: &Self) {
        let (clips, unreadable) = {
            let other = other.state();
            (other.clips.clone(), other.unreadable.clone())
        };
        let mut state = self.state();
        state.loads = state.loads.wrapping_add(1);
        (state.clips, state.unreadable) = (clips, unreadable);
        state.publish();
    }

    /// A pattern; an empty one if nobody has touched it.
    pub fn get(&self, which: usize) -> Arc<Clip> {
        let clip = self.state().clips.get(which).cloned().flatten();
        clip.unwrap_or_default()
    }

    /// Whether a pattern has notes.
    pub fn has_notes(&self, which: usize) -> bool {
        !self.get(which).notes().is_empty()
    }

    /// Why the saved patterns are missing, if they could not be read.
    pub fn problem(&self) -> Option<LoadError> {
        self.state().unreadable.as_ref().map(|(_, e)| *e)
    }

    /// Changes whenever another sound was loaded.
    pub fn loads(&self) -> usize {
        self.state().loads
    }

    /// Exchanges a pattern. The same one again changes nothing.
    pub fn set(&self, which: usize, clip: Arc<Clip>) {
        let mut state = self.state();
        let new = (*clip != Clip::default()).then_some(clip);
        match state.clips.get_mut(which) {
            Some(place) if *place != new => *place = new,
            _ => return,
        }
        state.unreadable = None;
        state.publish();
    }

    /// All patterns as text for a DAW project; nothing if there are none.
    pub fn save(&self) -> Option<String> {
        let state = self.state();
        if let Some((text, _)) = &state.unreadable {
            return Some(text.clone());
        }
        if state.clips.iter().all(Option::is_none) {
            return None;
        }
        let clip = |c: &Arc<Clip>| {
            let notes = c.notes().iter();
            let notes: Vec<Value> = notes
                .map(|n| json!([n.start, n.length, n.note, n.velocity, n.chance]))
                .collect();
            json!({"beats": c.beats(), "notes": notes})
        };
        let clips = state.clips.iter().map(|c| c.as_ref().map(clip));
        let clips: Vec<Option<Value>> = clips.collect();
        Some(json!({"format": FORMAT, "clips": clips}).to_string())
    }

    /// Takes over what [`ClipStore::save`] gave, or no patterns. A text that cannot be read is
    /// kept until the user changes something, so that saving does not destroy it.
    pub fn load(&self, text: Option<&str>) -> Result<(), LoadError> {
        let loaded = text.map_or_else(|| Ok(Clips::default()), read);
        let mut state = self.state();
        let result = loaded.as_ref().map(|_| ()).map_err(|e| *e);
        state.unreadable = text.map(str::to_owned).zip(result.err());
        state.loads = state.loads.wrapping_add(1);
        state.clips = loaded.unwrap_or_default();
        state.publish();
        result
    }

    /// Opens the way to a new audio thread and closes the one before. The end already holds
    /// the patterns.
    pub(crate) fn connect(&self) -> Output<Clips> {
        let mut state = self.state();
        let (input, output) = TripleBuffer::new(&state.clips).split();
        state.audio = Some(input);
        output
    }
}

fn read(text: &str) -> Result<Clips, LoadError> {
    let value: Value = serde_json::from_str(text).map_err(|_| LoadError::Damaged)?;
    if value["format"].as_u64().ok_or(LoadError::Damaged)? > FORMAT {
        return Err(LoadError::TooNew);
    }
    let saved = value["clips"].as_array().ok_or(LoadError::Damaged)?;
    let mut clips = Clips::default();
    for (to, from) in clips.iter_mut().zip(saved).filter(|(_, f)| !f.is_null()) {
        let beats = from["beats"].as_u64().ok_or(LoadError::Damaged)?;
        let notes = from["notes"].as_array().ok_or(LoadError::Damaged)?;
        let notes: Option<Vec<ClipNote>> = notes.iter().map(note).collect();
        let clip = Clip::new(notes.ok_or(LoadError::Damaged)?, beats as usize);
        *to = Some(Arc::new(clip));
    }
    Ok(clips)
}

fn note(value: &Value) -> Option<ClipNote> {
    let number = |i: usize| value[i].as_f64().map(|v| v as f32);
    Some(ClipNote {
        start: number(0)?,
        length: number(1)?,
        note: value[2].as_u64()?.try_into().ok()?,
        velocity: number(3)?,
        chance: number(4)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(note: u8) -> Arc<Clip> {
        let note = ClipNote {
            start: 0.75,
            length: 1.0 / 3.0,
            note,
            velocity: 0.7,
            chance: 0.4,
        };
        Arc::new(Clip::new(vec![note], 8))
    }

    #[test]
    fn patterns_survive_a_project() {
        let store = ClipStore::default();
        assert_eq!(store.save(), None, "nothing to save at the start");
        store.set(2, clip(60));
        store.set(11, clip(62));
        store.set(99, clip(1));
        let text = store.save().unwrap();
        let other = ClipStore::default();
        other.set(0, clip(1));
        other.load(Some(&text)).unwrap();
        assert_eq!(other.get(2), clip(60));
        assert!(other.has_notes(11) && !other.has_notes(0));
        assert_eq!(other.save().unwrap(), text);
        other.load(None).unwrap();
        assert_eq!(other.save(), None);
    }

    #[test]
    fn what_cannot_be_read_is_kept_for_saving() {
        let store = ClipStore::default();
        let newer = r#"{"format":2,"songs":[]}"#;
        assert_eq!(store.load(Some(newer)), Err(LoadError::TooNew));
        assert_eq!(store.save().as_deref(), Some(newer));
        for damaged in [
            "",
            "{}",
            r#"{"format":1,"clips":[3]}"#,
            r#"{"format":1,"clips":[{"beats":4,"notes":[[0,1,300,1,1]]}]}"#,
        ] {
            assert_eq!(store.load(Some(damaged)), Err(LoadError::Damaged));
        }
        store.load(Some(newer)).unwrap_err();
        store.set(0, Arc::default());
        assert_eq!(store.save().as_deref(), Some(newer), "nothing was changed");
        assert_eq!(store.problem(), Some(LoadError::TooNew));
        store.set(0, clip(60));
        assert!(store.save().unwrap().contains("beats") && store.problem().is_none());
    }

    #[test]
    fn old_patterns_are_freed_here_and_only_when_the_audio_thread_let_them_go() {
        let store = ClipStore::default();
        store.set(0, clip(0));
        let mut audio = store.connect();
        let playing = audio.read()[0].clone();
        for i in 1..100 {
            store.set(0, clip(i));
        }
        let kept = store.state().kept.len();
        // The one that plays, and at most the three places of the triple buffer.
        assert!((2..=5).contains(&kept), "{kept}");
        assert!(Arc::strong_count(playing.as_ref().unwrap()) > 1);
        assert_eq!(audio.read()[0], Some(clip(99)));
    }
}
