//! A whole sound in one piece: for presets, for the last sound of the app, and for going back
//! to an earlier one.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use soundify_dsp::OSCILLATOR_COUNT;

use crate::own_table::{LoadError, MAX_NAME};
use crate::params::ParamId;
use crate::shared::SharedState;
use crate::store::ParamAccess;

/// Number of the format that [`Preset::to_text`] writes.
const FORMAT: u64 = 1;

/// Names of everything in a sound that is no parameter, as DAW projects and presets save it.
/// Never change them.
const TABLES: [&str; OSCILLATOR_COUNT] = [
    "osc_a_own_table_data",
    "osc_b_own_table_data",
    "osc_c_own_table_data",
];
const SAMPLES: [&str; OSCILLATOR_COUNT] = [
    "osc_a_sample_data",
    "osc_b_sample_data",
    "osc_c_sample_data",
];
/// Only where the instruments are.
const INSTRUMENTS: [&str; OSCILLATOR_COUNT] =
    ["osc_a_instrument", "osc_b_instrument", "osc_c_instrument"];
const MATRIX: &str = "modulation_data";
const ROOM: &str = "room_data";
const CLIPS: &str = "clip_data";
/// Name of the preset, for people.
const NAME: &str = "preset_name";

/// Saved texts by name.
pub type Fields = BTreeMap<String, String>;

impl SharedState {
    /// Everything of the sound that is no parameter, for a DAW project or a preset.
    pub fn save_fields(&self) -> Fields {
        let own = |keys: [&'static str; OSCILLATOR_COUNT],
                   save: &dyn Fn(usize) -> Option<String>| {
            let all = keys.into_iter().enumerate();
            let some = all.filter_map(|(which, key)| Some((key.to_owned(), save(which)?)));
            some.collect::<Vec<_>>()
        };
        let one = |key: &str, text: Option<String>| text.map(|text| (key.to_owned(), text));
        let name = self.preset_name();
        own(TABLES, &|which| self.own_tables().save(which))
            .into_iter()
            .chain(own(SAMPLES, &|which| self.own_samples().save(which)))
            .chain(own(INSTRUMENTS, &|which| self.instruments().save(which)))
            .chain(one(MATRIX, self.matrix().save()))
            .chain(one(ROOM, self.room().save()))
            .chain(one(CLIPS, self.clips().save()))
            .chain(one(NAME, (!name.is_empty()).then_some(name)))
            .collect()
    }

    /// Takes over what [`SharedState::save_fields`] gave. What is missing goes back to the
    /// start: nothing of the sound before may stay. Returns names and problems of what could
    /// not be read; it is kept and saved again.
    pub fn load_fields(&self, saved: &Fields) -> Vec<(&'static str, LoadError)> {
        let text = |key: &str| saved.get(key).map(String::as_str);
        let mut problems = Vec::new();
        let mut check = |key, result: Result<(), LoadError>| {
            problems.extend(result.err().map(|e| (key, e)));
        };
        for (which, key) in TABLES.into_iter().enumerate() {
            check(key, self.own_tables().load(which, text(key)));
        }
        for (which, key) in SAMPLES.into_iter().enumerate() {
            check(key, self.own_samples().load(which, text(key)));
        }
        for (which, key) in INSTRUMENTS.into_iter().enumerate() {
            check(key, self.instruments().load(which, text(key)));
        }
        check(MATRIX, self.matrix().load(text(MATRIX)));
        check(ROOM, self.room().load(text(ROOM)));
        check(CLIPS, self.clips().load(text(CLIPS)));
        self.set_preset_name(text(NAME).unwrap_or_default());
        problems
    }
}

/// A sound that can be written to a file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Preset {
    /// Knob positions by the key of the parameter. Those that are missing have their start
    /// position.
    pub positions: BTreeMap<String, f32>,
    /// Everything else, see [`SharedState::save_fields`].
    pub fields: Fields,
    /// Quarter notes per minute. Only for the last sound of the app: presets leave the tempo.
    pub tempo: Option<f32>,
}

impl Preset {
    /// Text for a file.
    pub fn to_text(&self) -> String {
        json!({
            "format": FORMAT,
            "params": self.positions,
            "fields": self.fields,
            "tempo": self.tempo,
        })
        .to_string()
    }

    /// Reads what [`Preset::to_text`] wrote.
    pub fn from_text(text: &str) -> Result<Self, LoadError> {
        let value: Value = serde_json::from_str(text).map_err(|_| LoadError::Damaged)?;
        if value["format"].as_u64().ok_or(LoadError::Damaged)? > FORMAT {
            return Err(LoadError::TooNew);
        }
        let entries = |key: &str| value[key].as_object().ok_or(LoadError::Damaged);
        let number = |v: &Value| v.as_f64().map(|v| v as f32).filter(|v| v.is_finite());
        Ok(Self {
            positions: entries("params")?
                .iter()
                .filter_map(|(key, v)| Some((key.clone(), number(v)?.clamp(0.0, 1.0))))
                .collect(),
            fields: entries("fields")?
                .iter()
                .filter_map(|(key, v)| Some((key.clone(), v.as_str()?.to_owned())))
                .collect(),
            tempo: number(&value["tempo"]),
        })
    }

    /// Makes it the current sound. Own sounds in it are computed, which can take a moment.
    /// Returns what could not be read.
    pub fn apply(
        &self,
        params: &dyn ParamAccess,
        shared: &SharedState,
    ) -> Vec<(&'static str, LoadError)> {
        for id in ParamId::all() {
            let spec = id.spec();
            let position = self.positions.get(&spec.key).copied();
            move_to(params, id, position.unwrap_or(spec.default));
        }
        if let Some(tempo) = self.tempo {
            shared.set_tempo(tempo);
        }
        shared.load_fields(&self.fields)
    }

    /// Name for people.
    pub fn name(&self) -> &str {
        self.fields.get(NAME).map_or("", String::as_str)
    }

    /// Changes the name.
    pub fn set_name(&mut self, name: &str) {
        let name = name.chars().take(MAX_NAME).collect();
        self.fields.insert(NAME.to_owned(), name);
    }
}

fn move_to(params: &dyn ParamAccess, id: ParamId, position: f32) {
    if params.get(id) != position {
        params.change(id, position);
    }
}

/// The sound at one moment. Quick to take: large parts are shared, not copied.
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// In the order of [`ParamId::all`].
    positions: Arc<[f32]>,
    shared: Arc<SharedState>,
    /// Of the shared state it was taken from.
    revision: u64,
}

impl Snapshot {
    /// The current sound. Instruments are read again if they are needed later.
    pub fn take(params: &dyn ParamAccess, shared: &SharedState) -> Self {
        Self::remember(params, shared, false)
    }

    /// The same, but it keeps instruments in memory. They can be large.
    pub fn take_with_instruments(params: &dyn ParamAccess, shared: &SharedState) -> Self {
        Self::remember(params, shared, true)
    }

    fn remember(params: &dyn ParamAccess, shared: &SharedState, large: bool) -> Self {
        // Before the rest: a change in between is then noticed later.
        let revision = shared.revision();
        Self {
            positions: ParamId::all().map(|id| params.get(id)).collect(),
            shared: Arc::new(shared.remember(large)),
            revision,
        }
    }

    /// Whether the knobs still stand like this.
    fn has_positions(&self, params: &dyn ParamAccess) -> bool {
        ParamId::all()
            .zip(&*self.positions)
            .all(|(id, p)| params.get(id) == *p)
    }

    /// Whether nothing was changed since it was taken.
    pub fn is_current(&self, params: &dyn ParamAccess, shared: &SharedState) -> bool {
        self.revision == shared.revision() && self.has_positions(params)
    }

    /// Makes it the current sound again.
    pub fn apply(&self, params: &dyn ParamAccess, shared: &SharedState) {
        for (id, position) in ParamId::all().zip(&*self.positions) {
            move_to(params, id, *position);
        }
        shared.take_sound(&self.shared);
    }

    /// For a file. Takes a moment if there are recordings.
    pub fn to_preset(&self) -> Preset {
        let keys = ParamId::all().map(|id| id.spec().key.clone());
        Preset {
            positions: keys.zip(self.positions.iter().copied()).collect(),
            fields: self.shared.save_fields(),
            tempo: None,
        }
    }

    /// The tempo when it was taken.
    pub fn tempo(&self) -> f32 {
        self.shared.tempo()
    }
}

/// Steps back that are kept.
const MAX_STEPS: usize = 100;
/// A DAW moves the knobs a little later than asked. After so many looks it has done so, or
/// it never will.
const SETTLING: u32 = 20;

/// Earlier sounds, to go back and forth between them.
#[derive(Debug, Default)]
pub struct History {
    back: Vec<Snapshot>,
    forth: Vec<Snapshot>,
    now: Option<Snapshot>,
    /// While this is not 0, the knobs may not have reached `now` yet.
    settling: u32,
}

/// Knobs as they were asked for, whether or not the DAW has moved them already.
struct Asked<'a> {
    params: &'a dyn ParamAccess,
    positions: RefCell<Vec<f32>>,
}

impl ParamAccess for Asked<'_> {
    fn get(&self, id: ParamId) -> f32 {
        let positions = self.positions.borrow();
        positions.get(id.index()).copied().unwrap_or_default()
    }

    fn begin(&self, id: ParamId) {
        self.params.begin(id);
    }

    fn set(&self, id: ParamId, position: f32) {
        if let Some(asked) = self.positions.borrow_mut().get_mut(id.index()) {
            *asked = position;
        }
        self.params.set(id, position);
    }

    fn end(&self, id: ParamId) {
        self.params.end(id);
    }
}

impl History {
    /// Looks for changes. Call it often, but not while a knob is being dragged. `touched` is
    /// false if the user did nothing since the last call: then moving knobs are automation of
    /// a DAW, which is no step.
    pub fn watch(&mut self, params: &dyn ParamAccess, shared: &SharedState, touched: bool) {
        let Some(now) = &self.now else {
            self.now = Some(Snapshot::take(params, shared));
            return;
        };
        if self.settling > 0 {
            self.settling -= 1;
            if now.has_positions(params) {
                self.settling = 0;
            } else if self.settling > 0 {
                return;
            }
        } else if !now.is_current(params, shared) {
            let counts = touched || now.revision != shared.revision();
            let before = self.now.replace(Snapshot::take(params, shared));
            if counts {
                self.push(before);
            }
            return;
        }
        if !now.is_current(params, shared) {
            self.now = Some(Snapshot::take(params, shared));
        }
    }

    fn push(&mut self, before: Option<Snapshot>) {
        self.forth.clear();
        self.back.extend(before);
        if self.back.len() > MAX_STEPS {
            self.back.remove(0);
        }
    }

    /// Lets `change` exchange the whole sound, as one step. It must use the access it gets.
    pub fn exchange<T>(
        &mut self,
        params: &dyn ParamAccess,
        shared: &SharedState,
        change: impl FnOnce(&dyn ParamAccess) -> T,
    ) -> T {
        let (before, result) = self.jump(params, shared, change);
        self.push(Some(before));
        result
    }

    /// Whether the DAW may still be moving knobs after a jump.
    pub fn is_settling(&self) -> bool {
        self.settling > 0
    }

    /// The current sound, with the knobs where they were asked to be.
    pub fn current(&self, params: &dyn ParamAccess, shared: &SharedState) -> Snapshot {
        let mut current = Snapshot::take(params, shared);
        if let Some(now) = self.now.as_ref().filter(|_| self.is_settling()) {
            current.positions = now.positions.clone();
        }
        current
    }

    /// Whether there is something to go back to.
    pub fn can_undo(&self) -> bool {
        !self.back.is_empty()
    }

    /// Whether there is something to go forth to.
    pub fn can_redo(&self) -> bool {
        !self.forth.is_empty()
    }

    /// Goes back one step.
    pub fn undo(&mut self, params: &dyn ParamAccess, shared: &SharedState) {
        if let Some(to) = self.back.pop() {
            let (from, ()) = self.jump(params, shared, |params| to.apply(params, shared));
            self.forth.push(from);
        }
    }

    /// Takes back the last step back.
    pub fn redo(&mut self, params: &dyn ParamAccess, shared: &SharedState) {
        if let Some(to) = self.forth.pop() {
            let (from, ()) = self.jump(params, shared, |params| to.apply(params, shared));
            self.back.push(from);
        }
    }

    /// Exchanges the sound and returns the one before.
    fn jump<T>(
        &mut self,
        params: &dyn ParamAccess,
        shared: &SharedState,
        change: impl FnOnce(&dyn ParamAccess) -> T,
    ) -> (Snapshot, T) {
        let before = self.current(params, shared);
        let asked = Asked {
            params,
            positions: RefCell::new(before.positions.to_vec()),
        };
        let result = change(&asked);
        let mut now = Snapshot::take(params, shared);
        now.positions = asked.positions.into_inner().into();
        self.now = Some(now);
        self.settling = SETTLING;
        (before, result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Assignment, InstrumentChoice, InstrumentSource, OwnSample, OwnTable, ParamStore};
    use soundify_dsp::{Clip, ModSource};

    fn changed() -> (ParamStore, SharedState) {
        let (params, shared) = (ParamStore::default(), SharedState::default());
        params.change(ParamId::FILTER_CUTOFF, 0.123_456_7);
        let table = OwnTable::new("Mine", &[vec![1.0, -1.0]]);
        shared.own_tables().set(1, Some(Arc::new(table)));
        let sample = OwnSample::new("Voice", 44_100, vec![[0.5, -0.5]; 9]);
        shared.own_samples().set(2, Some(Arc::new(sample)));
        shared.instruments().set(
            0,
            Some(InstrumentChoice {
                name: "Kalimba".into(),
                source: InstrumentSource::Catalog("kalimba".into()),
            }),
        );
        shared
            .matrix()
            .assign(ModSource::Lfo(0), ParamId::FILTER_CUTOFF);
        shared.clips().set(3, Arc::new(Clip::new(Vec::new(), 8)));
        shared.set_preset_name("Test");
        (params, shared)
    }

    fn preset(params: &ParamStore, shared: &SharedState) -> Preset {
        Snapshot::take(params, shared).to_preset()
    }

    #[test]
    fn a_preset_brings_back_the_whole_sound() {
        let (params, shared) = changed();
        let saved = preset(&params, &shared);
        assert_eq!(saved.fields.len(), 6);
        let read = Preset::from_text(&saved.to_text()).unwrap();
        assert_eq!(read, saved);
        let (other, others) = (ParamStore::default(), SharedState::default());
        assert_eq!(read.apply(&other, &others), []);
        assert_eq!(preset(&other, &others), saved);
        assert_eq!(others.preset_name(), "Test");
        // An empty one is the start sound.
        Preset::default().apply(&params, &shared);
        let fresh = preset(&ParamStore::default(), &SharedState::default());
        assert_eq!(preset(&params, &shared), fresh);
    }

    #[test]
    fn odd_files_are_refused_or_repaired() {
        for bad in [
            "",
            "{}",
            "[]",
            r#"{"format":1}"#,
            r#"{"format":1,"params":{}}"#,
        ] {
            assert_eq!(Preset::from_text(bad), Err(LoadError::Damaged), "{bad}");
        }
        let newer = r#"{"format":2,"params":{},"fields":{}}"#;
        assert_eq!(Preset::from_text(newer), Err(LoadError::TooNew));
        let odd = r#"{"format":1,"params":{"master":7,"gone":0.5,"osc_a_level":"x"},
                      "fields":{"room_data":"?","x":3}}"#;
        let (params, shared) = (ParamStore::default(), SharedState::default());
        let problems = Preset::from_text(odd).unwrap().apply(&params, &shared);
        assert_eq!(problems, [("room_data", LoadError::Damaged)]);
        assert_eq!(params.get(ParamId::MASTER), 1.0);
    }

    #[test]
    fn steps_go_back_and_forth() {
        let (params, shared) = changed();
        let first = preset(&params, &shared);
        let mut history = History::default();
        history.watch(&params, &shared, true);
        history.watch(&params, &shared, true);
        assert!(!history.can_undo());
        params.change(ParamId::MASTER, 0.1);
        history.watch(&params, &shared, true);
        shared.matrix().edit(Vec::<Assignment>::clear);
        shared.own_tables().set(1, None);
        history.watch(&params, &shared, false);
        let last = preset(&params, &shared);
        history.undo(&params, &shared);
        assert_eq!(shared.matrix().assignments().len(), 1);
        assert_eq!(params.get(ParamId::MASTER), 0.1);
        history.watch(&params, &shared, true);
        history.undo(&params, &shared);
        assert_eq!(preset(&params, &shared), first);
        assert!(!history.can_undo() && history.can_redo());
        history.undo(&params, &shared);
        history.redo(&params, &shared);
        history.redo(&params, &shared);
        assert_eq!(preset(&params, &shared), last);
        // A new change ends the way forth.
        history.undo(&params, &shared);
        history.watch(&params, &shared, false);
        params.change(ParamId::MASTER, 0.9);
        history.watch(&params, &shared, true);
        assert!(!history.can_redo());
    }

    /// Moves its knobs only when told to, like a DAW between two blocks.
    #[derive(Default)]
    struct Late {
        params: ParamStore,
        waiting: RefCell<Vec<(ParamId, f32)>>,
    }

    impl Late {
        fn block(&self) {
            for (id, position) in self.waiting.take() {
                self.params.change(id, position);
            }
        }
    }

    impl ParamAccess for Late {
        fn get(&self, id: ParamId) -> f32 {
            self.params.get(id)
        }
        fn begin(&self, _: ParamId) {}
        fn set(&self, id: ParamId, position: f32) {
            self.waiting.borrow_mut().push((id, position));
        }
        fn end(&self, _: ParamId) {}
    }

    #[test]
    fn a_daw_that_moves_the_knobs_later_does_not_mix_sounds() {
        let (late, shared) = (Late::default(), SharedState::default());
        let start = late.get(ParamId::MASTER);
        let sound = |position| Preset {
            positions: BTreeMap::from([("master".to_owned(), position)]),
            ..Preset::default()
        };
        let mut history = History::default();
        history.watch(&late, &shared, true);
        history.exchange(&late, &shared, |p| sound(0.1).apply(p, &shared));
        history.watch(&late, &shared, true);
        // The same as the knob still shows, but not what was asked for last.
        history.exchange(&late, &shared, |p| sound(start).apply(p, &shared));
        late.block();
        history.watch(&late, &shared, true);
        assert!(!history.is_settling());
        assert_eq!(late.get(ParamId::MASTER), start);
        history.undo(&late, &shared);
        late.block();
        assert_eq!(late.get(ParamId::MASTER), 0.1);
        history.undo(&late, &shared);
        late.block();
        assert_eq!(late.get(ParamId::MASTER), start);
        assert!(!history.can_undo());
    }

    #[test]
    fn automation_is_no_step() {
        let (params, shared) = changed();
        let mut history = History::default();
        for i in 0..5 {
            params.change(ParamId::MASTER, i as f32 / 10.0);
            history.watch(&params, &shared, false);
        }
        assert!(!history.can_undo());
    }
}
