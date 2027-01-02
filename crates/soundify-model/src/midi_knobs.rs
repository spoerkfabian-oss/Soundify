//! Which controls of MIDI keyboards turn which knobs. A matter of the computer and its
//! keyboards, not of sounds or projects.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::params::ParamId;

#[derive(Debug, Default)]
struct State {
    offered: bool,
    knobs: BTreeMap<u8, ParamId>,
    /// Gets the next control that moves.
    waiting: Option<ParamId>,
    /// The waiting knob was seen in this picture.
    seen: bool,
    revision: u64,
    /// How often a control turned a knob.
    turns: u64,
}

/// The connections. Contains a lock, so the audio thread must not touch it.
#[derive(Debug, Default)]
pub struct MidiKnobs(Mutex<State>);

/// Whether a controller number may turn a knob: not the pedal, and nothing that belongs to
/// the protocol (banks, registered parameters, channel modes).
fn is_control(cc: u8) -> bool {
    !matches!(cc, 0 | 6 | 32 | 38 | 64 | 96..=101 | 120..)
}

impl MidiKnobs {
    fn lock(&self) -> MutexGuard<'_, State> {
        // Every change is complete in itself, so a panic elsewhere leaves nothing half done.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the interface offers it. Not in the plugin: there the DAW does it.
    pub fn is_offered(&self) -> bool {
        self.lock().offered
    }

    /// Takes over what was saved, by the keys of the parameters, and offers it from now on.
    /// Unknown keys are left out.
    pub fn load(&self, saved: &BTreeMap<u8, String>) {
        let known = |(cc, key): (&u8, &String)| {
            let id = ParamId::all().find(|id| id.spec().key == *key)?;
            is_control(*cc).then_some((*cc, id))
        };
        let mut state = self.lock();
        state.offered = true;
        state.knobs = saved.iter().filter_map(known).collect();
    }

    /// To be saved.
    pub fn save(&self) -> BTreeMap<u8, String> {
        let key = |(cc, id): (&u8, &ParamId)| (*cc, id.spec().key.to_string());
        self.lock().knobs.iter().map(key).collect()
    }

    /// Counts the changes.
    pub fn revision(&self) -> u64 {
        self.lock().revision
    }

    /// All connections by the number of the control.
    pub fn all(&self) -> Vec<(u8, ParamId)> {
        self.lock()
            .knobs
            .iter()
            .map(|(cc, id)| (*cc, *id))
            .collect()
    }

    /// The control that turns a knob.
    pub fn control_of(&self, id: ParamId) -> Option<u8> {
        let state = self.lock();
        let mut all = state.knobs.iter();
        all.find(|(_, knob)| **knob == id).map(|(cc, _)| *cc)
    }

    /// The next control that moves turns this knob. `None` waits no more.
    pub fn wait_for(&self, id: Option<ParamId>) {
        let mut state = self.lock();
        state.waiting = id;
        // It may have been drawn before it began to wait.
        state.seen = true;
    }

    /// Call when a knob is drawn. Whether it is the one that waits.
    pub fn waits(&self, id: ParamId) -> bool {
        let mut state = self.lock();
        let waits = state.waiting == Some(id);
        state.seen |= waits;
        waits
    }

    /// Call at the end of every picture. A knob that is not on the screen any more waits no
    /// longer, or a control would take it much later, unnoticed.
    pub fn end_picture(&self) {
        let mut state = self.lock();
        if !state.seen {
            state.waiting = None;
        }
        state.seen = false;
    }

    /// Counts how often a control turned a knob.
    pub fn turns(&self) -> u64 {
        self.lock().turns
    }

    /// The knob that waits for a control.
    pub fn waiting(&self) -> Option<ParamId> {
        self.lock().waiting
    }

    /// Takes a control away from its knob.
    pub fn forget(&self, cc: u8) {
        let mut state = self.lock();
        if state.knobs.remove(&cc).is_some() {
            state.revision += 1;
        }
    }

    /// A control was moved. Returns the knob that it turns.
    pub(crate) fn moved(&self, cc: u8) -> Option<ParamId> {
        if !is_control(cc) {
            return None;
        }
        let mut state = self.lock();
        if let Some(id) = state.waiting.take() {
            // One control for each knob.
            state.knobs.retain(|_, knob| *knob != id);
            state.knobs.insert(cc, id);
            state.revision += 1;
        }
        let id = state.knobs.get(&cc).copied()?;
        state.turns += 1;
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waiting_knob_gets_the_next_control() {
        let knobs = MidiKnobs::default();
        assert!(!knobs.is_offered());
        assert_eq!(knobs.moved(74), None);
        knobs.wait_for(Some(ParamId::FILTER_CUTOFF));
        // The pedal, a bank and "all notes off" are none.
        for cc in [64, 0, 32, 101, 123] {
            assert_eq!(knobs.moved(cc), None);
        }
        assert_eq!(knobs.moved(74), Some(ParamId::FILTER_CUTOFF));
        assert_eq!((knobs.waiting(), knobs.revision()), (None, 1));
        // Another control for the same knob takes the place of the first.
        knobs.wait_for(Some(ParamId::FILTER_CUTOFF));
        assert_eq!(knobs.moved(20), Some(ParamId::FILTER_CUTOFF));
        assert_eq!(knobs.moved(74), None);
        assert_eq!(knobs.control_of(ParamId::FILTER_CUTOFF), Some(20));
        // A control that is used already changes over.
        knobs.wait_for(Some(ParamId::MASTER));
        assert_eq!(knobs.moved(20), Some(ParamId::MASTER));
        assert_eq!(knobs.all(), [(20, ParamId::MASTER)]);
        knobs.forget(20);
        assert_eq!((knobs.moved(20), knobs.revision()), (None, 4));
    }

    #[test]
    fn a_knob_that_left_the_screen_waits_no_longer() {
        let knobs = MidiKnobs::default();
        knobs.wait_for(Some(ParamId::MASTER));
        knobs.end_picture();
        for _ in 0..3 {
            assert!(knobs.waits(ParamId::MASTER) && !knobs.waits(ParamId::FILTER_CUTOFF));
            knobs.end_picture();
        }
        assert!(!knobs.waits(ParamId::FILTER_CUTOFF));
        knobs.end_picture();
        assert_eq!((knobs.waiting(), knobs.moved(74)), (None, None));
    }

    #[test]
    fn connections_are_saved_by_key() {
        let knobs = MidiKnobs::default();
        let key = ParamId::MASTER.spec().key.to_string();
        let good = BTreeMap::from([(7, key)]);
        let mut saved = good.clone();
        saved.insert(8, "from the future".into());
        saved.insert(64, good[&7].clone());
        knobs.load(&saved);
        assert!(knobs.is_offered());
        assert_eq!(knobs.save(), good);
    }
}
