//! The instruments of many recordings that the oscillators play.
//!
//! Sounds only save where an instrument comes from. It is loaded on a thread of its own and
//! then handed to the audio thread like own wavetables: the newest state wins, nobody waits,
//! and nothing is freed there.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use soundify_dsp::{Multisample, OwnInstruments, OSCILLATOR_COUNT};
use triple_buffer::{Input, Output, TripleBuffer};

use crate::own_table::{LoadError, MAX_NAME};

/// Number of the format that [`InstrumentChoice::to_text`] writes.
const FORMAT: u64 = 1;
/// Longer ones are no paths.
const MAX_PLACE: usize = 10_000;

/// Where an instrument comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstrumentSource {
    /// Part of Soundify.
    BuiltIn(String),
    /// From the list of downloads.
    Catalog(String),
    /// The path of an SFZ file.
    File(String),
}

/// An instrument that the user chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstrumentChoice {
    /// What to show, also if it cannot be loaded.
    pub name: String,
    /// Where it is.
    pub source: InstrumentSource,
}

impl InstrumentChoice {
    /// Text for a DAW project.
    pub fn to_text(&self) -> String {
        let (kind, place) = match &self.source {
            InstrumentSource::BuiltIn(id) => ("built_in", id),
            InstrumentSource::Catalog(id) => ("catalog", id),
            InstrumentSource::File(path) => ("file", path),
        };
        serde_json::json!({ "format": FORMAT, "name": self.name, kind: place }).to_string()
    }

    /// Reads what [`InstrumentChoice::to_text`] wrote.
    pub fn from_text(text: &str) -> Result<Self, LoadError> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|_| LoadError::Damaged)?;
        if value["format"].as_u64().ok_or(LoadError::Damaged)? > FORMAT {
            return Err(LoadError::TooNew);
        }
        let place = |kind: &str| {
            let place = value[kind].as_str().filter(|p| p.len() <= MAX_PLACE);
            place.map(str::to_owned)
        };
        let source = place("built_in")
            .map(InstrumentSource::BuiltIn)
            .or_else(|| place("catalog").map(InstrumentSource::Catalog))
            .or_else(|| place("file").map(InstrumentSource::File))
            .ok_or(LoadError::Damaged)?;
        let name = value["name"].as_str().ok_or(LoadError::Damaged)?;
        Ok(Self {
            name: name.chars().take(MAX_NAME).collect(),
            source,
        })
    }
}

/// An instrument that is ready to play.
#[derive(Debug, Clone)]
pub struct LoadedInstrument {
    /// Its name.
    pub name: String,
    /// What the engine plays.
    pub playable: Arc<Multisample>,
    /// Recordings that could not be read.
    pub missing: usize,
}

/// Loads an instrument, or says why it cannot. Slow.
pub type InstrumentLoader = fn(&InstrumentSource) -> Result<LoadedInstrument, String>;

/// Threads for one oscillator. The second one lets a new choice overtake a slow one; who
/// clicks through a list must not start dozens.
const MOST_THREADS: usize = 2;

/// How far the instrument of an oscillator is.
#[derive(Debug, Clone, Default)]
pub enum InstrumentStatus {
    /// None was chosen.
    #[default]
    Empty,
    /// It is being read.
    Loading,
    /// It plays.
    Ready(LoadedInstrument),
    /// It cannot be loaded; for people.
    Failed(String),
}

#[derive(Default)]
struct Slot {
    choice: Option<InstrumentChoice>,
    status: InstrumentStatus,
    /// A saved one that this version cannot read, as it was. Saving writes it again.
    unreadable: Option<String>,
    /// Counts the choices: a slow thread must not replace a newer one.
    turn: u64,
    /// The newest choice that a thread has taken.
    taken: Option<u64>,
    /// Threads that are loading.
    threads: usize,
}

#[derive(Default)]
struct State {
    slots: [Slot; OSCILLATOR_COUNT],
    loader: Option<InstrumentLoader>,
    playable: OwnInstruments,
    audio: Option<Input<OwnInstruments>>,
    /// Every one that the audio thread may still hold.
    kept: Vec<Arc<Multisample>>,
    revision: u64,
}

/// An instrument that a thread shall load.
struct Job {
    loader: InstrumentLoader,
    source: InstrumentSource,
    turn: u64,
}

impl State {
    /// The choice of an oscillator, if it waits to be loaded and no thread has it.
    fn take_job(&mut self, which: usize) -> Option<Job> {
        let loader = self.loader?;
        let slot = self.slots.get_mut(which)?;
        let waits = matches!(slot.status, InstrumentStatus::Loading);
        if !waits || slot.taken == Some(slot.turn) {
            return None;
        }
        let source = slot.choice.as_ref()?.source.clone();
        slot.taken = Some(slot.turn);
        Some(Job {
            loader,
            source,
            turn: slot.turn,
        })
    }

    fn hand_over(&mut self, which: usize, playable: Option<Arc<Multisample>>) {
        // Every one only once, or they would keep each other.
        let new = playable
            .iter()
            .filter(|p| !self.kept.iter().any(|k| Arc::ptr_eq(k, p)));
        let new: Vec<_> = new.cloned().collect();
        self.kept.extend(new);
        self.playable[which] = playable;
        if let Some(audio) = &mut self.audio {
            // Twice, or an old one would stay in the buffer in between. They can be large.
            audio.write(self.playable.clone());
            audio.write(self.playable.clone());
        }
        // Only this list knows them any more: nobody can get at them again.
        self.kept.retain(|t| Arc::strong_count(t) > 1);
    }
}

/// One instrument for every oscillator. Contains a lock, so the audio thread must not touch it.
#[derive(Default)]
pub struct InstrumentStore(Arc<(Mutex<State>, Condvar)>);

impl std::fmt::Debug for InstrumentStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstrumentStore").finish_non_exhaustive()
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    // Every change is complete in itself, so a panic elsewhere leaves nothing half done.
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl InstrumentStore {
    /// How instruments are loaded. Without it nothing is; call it once at the start.
    pub fn set_loader(&self, loader: InstrumentLoader) {
        lock(&self.0 .0).loader = Some(loader);
        for which in 0..OSCILLATOR_COUNT {
            self.start(which);
        }
    }

    /// Counts the changes, so that others notice them.
    pub(crate) fn revision(&self) -> u64 {
        lock(&self.0 .0).revision
    }

    /// The chosen instrument of oscillator `which`.
    pub fn choice(&self, which: usize) -> Option<InstrumentChoice> {
        lock(&self.0 .0).slots.get(which)?.choice.clone()
    }

    /// How far it is.
    pub fn status(&self, which: usize) -> InstrumentStatus {
        let state = lock(&self.0 .0);
        let slot = state.slots.get(which);
        slot.map(|s| s.status.clone()).unwrap_or_default()
    }

    /// Chooses another instrument, or none. The one before plays until the new one is loaded.
    /// Choosing the same again loads it again.
    pub fn set(&self, which: usize, choice: Option<InstrumentChoice>) {
        let mut state = lock(&self.0 .0);
        let Some(slot) = state.slots.get_mut(which) else {
            return;
        };
        slot.turn += 1;
        slot.unreadable = None;
        slot.status = match choice {
            Some(_) => InstrumentStatus::Loading,
            None => InstrumentStatus::Empty,
        };
        slot.choice = choice;
        let none = slot.choice.is_none();
        state.revision += 1;
        if none {
            state.hand_over(which, None);
        }
        drop(state);
        self.0 .1.notify_all();
        self.start(which);
    }

    fn start(&self, which: usize) {
        let mut state = lock(&self.0 .0);
        let Some(slot) = state.slots.get(which) else {
            return;
        };
        // One that is busy takes the newest choice when it is done. Built-in ones are quick and
        // do not wait: the others may hang on a network that does not answer.
        let built_in = slot.choice.as_ref().map(|c| &c.source);
        let built_in = matches!(built_in, Some(InstrumentSource::BuiltIn(_)));
        if slot.threads >= MOST_THREADS && !built_in {
            return;
        }
        let Some(mut job) = state.take_job(which) else {
            return;
        };
        state.slots[which].threads += 1;
        drop(state);
        let shared = self.0.clone();
        std::thread::spawn(move || {
            soundify_profiling::register_thread("Instrument");
            soundify_profiling::zone!("Load instrument");
            loop {
                let Job {
                    loader,
                    source,
                    turn,
                } = job;
                // Files come from anywhere. Whatever happens, the interface must not wait for
                // ever.
                let loaded = catch_unwind(AssertUnwindSafe(|| loader(&source)));
                let loaded = loaded.unwrap_or_else(|_| Err("the instrument is damaged".into()));
                let mut state = lock(&shared.0);
                let slot = &mut state.slots[which];
                if slot.turn == turn {
                    let playable = loaded.as_ref().ok().map(|l| l.playable.clone());
                    slot.status = match loaded {
                        Ok(loaded) => InstrumentStatus::Ready(loaded),
                        Err(problem) => InstrumentStatus::Failed(problem),
                    };
                    state.hand_over(which, playable);
                }
                let Some(next) = state.take_job(which) else {
                    state.slots[which].threads -= 1;
                    drop(state);
                    shared.1.notify_all();
                    return;
                };
                job = next;
            }
        });
    }

    /// Waits until nothing is being loaded any more. Not for the interface or the audio thread.
    pub fn wait(&self) {
        let mut state = lock(&self.0 .0);
        let busy = |s: &State| {
            let loading = |s: &Slot| matches!(s.status, InstrumentStatus::Loading);
            s.loader.is_some() && s.slots.iter().any(loading)
        };
        while busy(&state) {
            let waited = self.0 .1.wait(state);
            state = waited.unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Takes over the instruments of another store. Ready ones are shared; those that are
    /// still being loaded are loaded here too. One that is here already stays.
    pub fn copy_from(&self, other: &Self) {
        let (slots, loader) = {
            let other = lock(&other.0 .0);
            let slot = |s: &Slot| (s.choice.clone(), s.status.clone(), s.unreadable.clone());
            (other.slots.each_ref().map(slot), other.loader)
        };
        {
            let mut state = lock(&self.0 .0);
            state.loader = state.loader.or(loader);
            state.revision += 1;
            for (which, (choice, status, unreadable)) in slots.into_iter().enumerate() {
                let playable = match &status {
                    InstrumentStatus::Ready(loaded) => Some(loaded.playable.clone()),
                    _ => None,
                };
                let slot = &mut state.slots[which];
                let usable = !matches!(slot.status, InstrumentStatus::Failed(_));
                if choice.is_some() && slot.choice == choice && usable {
                    continue;
                }
                slot.turn += 1;
                (slot.choice, slot.status, slot.unreadable) = (choice, status, unreadable);
                state.hand_over(which, playable);
            }
        }
        for which in 0..OSCILLATOR_COUNT {
            self.start(which);
        }
    }

    /// Takes over what another store chose without loading anything. With `large`, those that
    /// are ready are kept in memory.
    pub(crate) fn remember(&self, other: &Self, large: bool) {
        let other = lock(&other.0 .0);
        let mut state = lock(&self.0 .0);
        for (to, from) in state.slots.iter_mut().zip(&other.slots) {
            to.choice.clone_from(&from.choice);
            to.unreadable.clone_from(&from.unreadable);
            to.status = match &from.status {
                InstrumentStatus::Ready(_) if !large => InstrumentStatus::Loading,
                status => status.clone(),
            };
        }
    }

    /// The choice for oscillator `which` as text for a DAW project.
    pub fn save(&self, which: usize) -> Option<String> {
        let state = lock(&self.0 .0);
        let slot = state.slots.get(which)?;
        let choice = slot.choice.as_ref().map(InstrumentChoice::to_text);
        slot.unreadable.clone().or(choice)
    }

    /// Takes over what [`InstrumentStore::save`] gave, or nothing. A text that cannot be read
    /// is kept until the user chooses something, so that saving does not destroy it.
    pub fn load(&self, which: usize, text: Option<&str>) -> Result<(), LoadError> {
        let choice = text.map(InstrumentChoice::from_text).transpose();
        self.set(which, choice.as_ref().ok().cloned().flatten());
        let (Err(problem), Some(text)) = (choice, text) else {
            return Ok(());
        };
        if let Some(slot) = lock(&self.0 .0).slots.get_mut(which) {
            slot.unreadable = Some(text.to_owned());
            slot.status = InstrumentStatus::Failed(problem.to_string());
        }
        Err(problem)
    }

    /// Opens the way to a new audio thread and closes the one before.
    pub(crate) fn connect(&self) -> Output<OwnInstruments> {
        let mut state = lock(&self.0 .0);
        let (input, output) = TripleBuffer::new(&state.playable).split();
        state.audio = Some(input);
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn choice(id: &str) -> Option<InstrumentChoice> {
        Some(InstrumentChoice {
            name: id.to_uppercase(),
            source: InstrumentSource::BuiltIn(id.into()),
        })
    }

    fn loader(source: &InstrumentSource) -> Result<LoadedInstrument, String> {
        let InstrumentSource::BuiltIn(id) = source else {
            return Err("gone".into());
        };
        match id.as_str() {
            "slow" => std::thread::sleep(std::time::Duration::from_millis(100)),
            "panic" => panic!("for the test"),
            _ => {}
        }
        Ok(LoadedInstrument {
            name: id.clone(),
            playable: Arc::new(Multisample::new(Vec::new(), Vec::new())),
            missing: 0,
        })
    }

    #[test]
    fn choices_are_saved_and_read() {
        for source in [
            InstrumentSource::BuiltIn("a".into()),
            InstrumentSource::Catalog("b".into()),
            InstrumentSource::File("C:\\My \"Sounds\"\\ä.sfz".into()),
        ] {
            let choice = InstrumentChoice {
                name: "Ä".into(),
                source,
            };
            assert_eq!(InstrumentChoice::from_text(&choice.to_text()), Ok(choice));
        }
        for bad in [
            "",
            "{}",
            "[]",
            r#"{"format":1,"name":"a"}"#,
            r#"{"format":1,"file":"a"}"#,
        ] {
            assert_eq!(InstrumentChoice::from_text(bad), Err(LoadError::Damaged));
        }
    }

    #[test]
    fn it_is_loaded_behind_the_scenes_and_handed_over() {
        let store = InstrumentStore::default();
        store.set(0, choice("a"));
        store.wait();
        assert!(matches!(store.status(0), InstrumentStatus::Loading));
        let mut audio = store.connect();
        store.set_loader(loader);
        store.wait();
        assert!(matches!(store.status(0), InstrumentStatus::Ready(_)));
        let first = audio.read()[0].clone().unwrap();
        // The slow one is overtaken by a newer choice.
        store.set(0, choice("slow"));
        assert!(audio.read()[0].is_some(), "the old one plays on");
        store.set(0, choice("b"));
        store.wait();
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(matches!(store.status(0), InstrumentStatus::Ready(l) if l.name == "b"));
        assert!(!Arc::ptr_eq(audio.read()[0].as_ref().unwrap(), &first));
        store.set(0, None);
        assert!(audio.read()[0].is_none() && store.save(0).is_none());
        store.set(9, choice("a"));
    }

    #[test]
    fn a_built_in_one_does_not_wait_for_files_that_hang() {
        static GATE: Mutex<()> = Mutex::new(());
        fn hanging(source: &InstrumentSource) -> Result<LoadedInstrument, String> {
            if let InstrumentSource::File(_) = source {
                drop(GATE.lock());
            }
            loader(source)
        }
        let gate = GATE.lock().unwrap();
        let store = InstrumentStore::default();
        store.set_loader(hanging);
        for _ in 0..3 {
            let source = InstrumentSource::File("far away".into());
            let name = "a".into();
            store.set(0, Some(InstrumentChoice { name, source }));
        }
        store.set(0, choice("b"));
        store.wait();
        assert!(matches!(store.status(0), InstrumentStatus::Ready(l) if l.name == "b"));
        drop(gate);
    }

    #[test]
    fn clicking_through_a_list_does_not_load_everything() {
        static NOW: AtomicUsize = AtomicUsize::new(0);
        static MOST: AtomicUsize = AtomicUsize::new(0);
        static ALL: AtomicUsize = AtomicUsize::new(0);
        fn counted(source: &InstrumentSource) -> Result<LoadedInstrument, String> {
            ALL.fetch_add(1, Ordering::SeqCst);
            let now = NOW.fetch_add(1, Ordering::SeqCst) + 1;
            MOST.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(50));
            NOW.fetch_sub(1, Ordering::SeqCst);
            match source {
                InstrumentSource::File(name) => loader(&InstrumentSource::BuiltIn(name.clone())),
                other => loader(other),
            }
        }
        let store = InstrumentStore::default();
        store.set_loader(counted);
        for i in 0..50 {
            let (name, source) = (String::new(), InstrumentSource::File(i.to_string()));
            store.set(0, Some(InstrumentChoice { name, source }));
        }
        store.wait();
        assert!(matches!(store.status(0), InstrumentStatus::Ready(l) if l.name == "49"));
        assert!(MOST.load(Ordering::SeqCst) <= MOST_THREADS);
        assert!(ALL.load(Ordering::SeqCst) < 10);
        // Another one afterwards is loaded as usual.
        store.set(0, choice("z"));
        store.wait();
        assert!(matches!(store.status(0), InstrumentStatus::Ready(l) if l.name == "z"));
    }

    #[test]
    fn instruments_that_were_used_twice_are_freed() {
        static ONE: Mutex<Option<Arc<Multisample>>> = Mutex::new(None);
        fn same(_: &InstrumentSource) -> Result<LoadedInstrument, String> {
            Ok(LoadedInstrument {
                name: String::new(),
                playable: ONE.lock().unwrap().clone().unwrap(),
                missing: 0,
            })
        }
        let one = Arc::new(Multisample::new(Vec::new(), Vec::new()));
        let left = Arc::downgrade(&one);
        *ONE.lock().unwrap() = Some(one);
        let store = InstrumentStore::default();
        store.set_loader(same);
        for which in [0, 1, 0] {
            store.set(which, choice("a"));
            store.wait();
        }
        *ONE.lock().unwrap() = None;
        store.set(0, None);
        store.set(1, None);
        assert_eq!(left.strong_count(), 0);
    }

    #[test]
    fn remembering_keeps_nothing_large_and_brings_it_back() {
        let store = InstrumentStore::default();
        store.set_loader(loader);
        store.set(0, choice("a"));
        store.wait();
        let ready = |s: &InstrumentStore| match s.status(0) {
            InstrumentStatus::Ready(loaded) => Some(loaded.playable),
            _ => None,
        };
        let playable = ready(&store).unwrap();
        let (small, large) = (InstrumentStore::default(), InstrumentStore::default());
        small.remember(&store, false);
        large.remember(&store, true);
        assert!(ready(&small).is_none());
        assert!(Arc::ptr_eq(&ready(&large).unwrap(), &playable));
        // The same one is not loaded again, another one is.
        store.copy_from(&small);
        assert!(Arc::ptr_eq(&ready(&store).unwrap(), &playable));
        store.set(0, choice("b"));
        store.copy_from(&small);
        store.wait();
        assert_eq!(store.choice(0), choice("a"));
        assert!(ready(&store).is_some());
    }

    #[test]
    fn what_cannot_be_loaded_is_not_forgotten() {
        let store = InstrumentStore::default();
        store.set_loader(loader);
        store.set(1, choice("panic"));
        store.wait();
        assert!(matches!(store.status(1), InstrumentStatus::Failed(_)));
        assert_eq!(store.save(1), choice("panic").map(|c| c.to_text()));
        let newer = r#"{"format":2}"#;
        assert_eq!(store.load(1, Some(newer)), Err(LoadError::TooNew));
        assert!(matches!(store.status(1), InstrumentStatus::Failed(_)));
        assert_eq!(store.save(1).as_deref(), Some(newer));
        assert_eq!(store.load(1, None), Ok(()));
        assert_eq!(store.save(1), None);
    }

    #[test]
    fn a_copy_shares_what_is_loaded_and_loads_the_rest() {
        let store = InstrumentStore::default();
        store.set_loader(loader);
        store.set(0, choice("a"));
        store.wait();
        store.set(1, choice("slow"));
        let copy = InstrumentStore::default();
        copy.copy_from(&store);
        copy.wait();
        let [mut a, mut b] = [&store, &copy].map(InstrumentStore::connect);
        assert!(Arc::ptr_eq(
            a.read()[0].as_ref().unwrap(),
            b.read()[0].as_ref().unwrap()
        ));
        assert!(b.read()[1].is_some());
    }
}
