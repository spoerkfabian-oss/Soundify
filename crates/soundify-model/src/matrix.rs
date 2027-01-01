//! The modulation matrix: which source moves which knob, and the shapes of the LFOs.
//!
//! Like own wavetables, these are no parameters: the interface or the DAW changes them, and
//! the newest state goes to the audio thread through a triple buffer.

use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{json, Value};
use soundify_dsp::{LfoPoint, LfoShape, ModSource, Route, LFO_COUNT, MAX_ROUTES};
use triple_buffer::{Input, Output, TripleBuffer};

use crate::own_table::LoadError;
use crate::params::ParamId;

/// Number of the format that [`ModMatrix::save`] writes.
const FORMAT: u64 = 1;

/// One source that moves one knob.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Assignment {
    /// What moves the knob.
    pub source: ModSource,
    /// A second source that decides how much of the way is gone: at 0 nothing moves.
    pub via: Option<ModSource>,
    /// Bends the way of the source, -1 to 1: above 0 it starts slowly, below 0 fast.
    pub curve: f32,
    /// The knob.
    pub target: ParamId,
    /// How far it moves at most, as a part of the whole way: -1 to 1.
    pub depth: f32,
    /// Moves it to both sides of its position instead of one.
    pub bipolar: bool,
    /// Off means that it is kept, but does nothing.
    pub enabled: bool,
}

impl Assignment {
    /// A new assignment as it is made by dragging a source onto a knob.
    pub fn new(source: ModSource, target: ParamId) -> Self {
        Self {
            source,
            via: None,
            curve: 0.0,
            target,
            depth: 0.25,
            bipolar: matches!(
                source,
                ModSource::Lfo(_) | ModSource::Note | ModSource::Random
            ),
            enabled: true,
        }
    }

    /// Lowest and highest knob position it reaches from `position`.
    pub fn range(&self, position: f32) -> (f32, f32) {
        let end = position + self.depth;
        let start = if self.bipolar {
            position - self.depth
        } else {
            position
        };
        (start.min(end).max(0.0), start.max(end).min(1.0))
    }
}

/// Name of a source in saved sounds. Never change one.
pub fn source_key(source: ModSource) -> String {
    match source {
        ModSource::Envelope(i) => format!("env_{}", i + 1),
        ModSource::Lfo(i) => format!("lfo_{}", i + 1),
        ModSource::Velocity => "velocity".into(),
        ModSource::Note => "note".into(),
        ModSource::Wheel => "mod_wheel".into(),
        ModSource::Pressure => "aftertouch".into(),
        ModSource::Random => "random".into(),
        ModSource::Macro(i) => format!("macro_{}", i + 1),
    }
}

/// Name of a source for the user.
pub fn source_name(source: ModSource) -> String {
    match source {
        ModSource::Envelope(i) => format!("Env {}", i + 1),
        ModSource::Lfo(i) => format!("LFO {}", i + 1),
        ModSource::Velocity => "Velocity".into(),
        ModSource::Note => "Note".into(),
        ModSource::Wheel => "Mod Wheel".into(),
        ModSource::Pressure => "Aftertouch".into(),
        ModSource::Random => "Random".into(),
        ModSource::Macro(i) => format!("Macro {}", i + 1),
    }
}

/// What the audio thread gets: the active assignments, those with the same target together.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Assigned {
    pub active: [Option<Assignment>; MAX_ROUTES],
    pub shapes: [LfoShape; LFO_COUNT],
}

impl Default for Assigned {
    fn default() -> Self {
        Self {
            active: [None; MAX_ROUTES],
            shapes: Default::default(),
        }
    }
}

impl Assigned {
    /// The assignments as the engine needs them. `position` returns knob positions.
    pub fn routes(&self, position: impl Fn(ParamId) -> f32) -> [Option<Route>; MAX_ROUTES] {
        self.active.map(|a| {
            let a = a?;
            let p = position(a.target);
            Some(Route {
                source: a.source,
                via: a.via,
                curve: a.curve,
                target: a.target.index(),
                part: a.target.part()?,
                position: if p.is_finite() {
                    p.clamp(0.0, 1.0)
                } else {
                    a.target.spec().default
                },
                depth: a.depth,
                bipolar: a.bipolar,
            })
        })
    }
}

/// The matrix and the shapes. Contains a lock, so the audio thread must not touch it; it
/// reads from the end that [`ModMatrix::connect`] returns.
#[derive(Debug, Default)]
pub struct ModMatrix(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    assignments: Vec<Assignment>,
    shapes: [LfoShape; LFO_COUNT],
    /// Saved assignments with sources or knobs that this version does not know. Saving
    /// writes them again.
    unknown: Vec<Value>,
    /// A saved matrix that this version cannot read. Saving writes it again until the user
    /// changes something.
    unreadable: Option<String>,
    audio: Option<Input<Assigned>>,
    revision: u64,
}

impl State {
    fn assigned(&self) -> Assigned {
        let mut active = [None; MAX_ROUTES];
        let used = self.assignments.iter().filter(|a| a.enabled);
        for (to, from) in active.iter_mut().zip(used) {
            *to = Some(*from);
        }
        // Empty places last.
        active.sort_by_key(|a| a.map_or(usize::MAX, |a| a.target.index()));
        Assigned {
            active,
            shapes: self.shapes,
        }
    }

    fn publish(&mut self) {
        self.revision += 1;
        let assigned = self.assigned();
        if let Some(audio) = &mut self.audio {
            audio.write(assigned);
        }
    }

    fn is_start(&self) -> bool {
        self.assignments.is_empty()
            && self.unknown.is_empty()
            && self.shapes == <[LfoShape; LFO_COUNT]>::default()
    }
}

impl ModMatrix {
    fn state(&self) -> MutexGuard<'_, State> {
        // Every change is complete in itself, so a panic elsewhere leaves nothing half done.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts the changes, so that others notice them.
    pub(crate) fn revision(&self) -> u64 {
        self.state().revision
    }

    /// All assignments in the order they were made.
    pub fn assignments(&self) -> Vec<Assignment> {
        self.state().assignments.clone()
    }

    /// Changes the assignments. Knobs that cannot be modulated and everything beyond
    /// [`MAX_ROUTES`] are dropped.
    pub fn edit(&self, change: impl FnOnce(&mut Vec<Assignment>)) {
        let mut state = self.state();
        change(&mut state.assignments);
        state.assignments.retain(|a| a.target.part().is_some());
        state.assignments.truncate(MAX_ROUTES);
        for a in &mut state.assignments {
            for value in [&mut a.depth, &mut a.curve] {
                *value = if value.is_finite() {
                    value.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
            }
        }
        state.unreadable = None;
        state.publish();
    }

    /// Adds an assignment. If the source already moves this knob, that one is switched on.
    /// False if there is no room.
    pub fn assign(&self, source: ModSource, target: ParamId) -> bool {
        let mut fits = true;
        self.edit(|all| {
            let mut same = all
                .iter_mut()
                .filter(|a| a.source == source && a.target == target);
            if let Some(a) = same.next() {
                a.enabled = true;
            } else {
                fits = all.len() < MAX_ROUTES;
                all.push(Assignment::new(source, target));
            }
        });
        fits
    }

    /// The shape of an LFO.
    pub fn shape(&self, lfo: usize) -> LfoShape {
        self.state().shapes.get(lfo).copied().unwrap_or_default()
    }

    /// Changes the shape of an LFO.
    pub fn set_shape(&self, lfo: usize, shape: LfoShape) {
        let mut state = self.state();
        if let Some(place) = state.shapes.get_mut(lfo) {
            *place = shape;
        }
        state.unreadable = None;
        state.publish();
    }

    /// Everything as text for a DAW project; nothing if it is as at the start.
    pub fn save(&self) -> Option<String> {
        let state = self.state();
        if state.unreadable.is_some() {
            return state.unreadable.clone();
        }
        if state.is_start() {
            return None;
        }
        let known = state.assignments.iter().map(|a| {
            let mut entry = json!({
                "source": source_key(a.source),
                "target": a.target.spec().key,
                "depth": a.depth,
                "bipolar": a.bipolar,
                "on": a.enabled,
            });
            // Only if used, so that older sounds stay as they were saved.
            if let Some(via) = a.via {
                entry["via"] = source_key(via).into();
            }
            if a.curve != 0.0 {
                entry["curve"] = a.curve.into();
            }
            entry
        });
        let shape = |s: &LfoShape| -> Vec<[f32; 3]> {
            s.points().iter().map(|p| [p.x, p.y, p.bend]).collect()
        };
        let all: Vec<Value> = known.chain(state.unknown.iter().cloned()).collect();
        let shapes: Vec<_> = state.shapes.iter().map(shape).collect();
        let text = json!({"format": FORMAT, "assignments": all, "lfo_shapes": shapes});
        Some(text.to_string())
    }

    /// Takes over what [`ModMatrix::save`] gave, or the start state.
    pub fn load(&self, text: Option<&str>) -> Result<(), LoadError> {
        let loaded = text.map_or_else(|| Ok(State::default()), read);
        let mut state = self.state();
        let (audio, revision) = (state.audio.take(), state.revision);
        let (new, result) = match loaded {
            Ok(new) => (new, Ok(())),
            Err(problem) => {
                let unreadable = text.map(str::to_owned);
                let new = State {
                    unreadable,
                    ..State::default()
                };
                (new, Err(problem))
            }
        };
        *state = State {
            audio,
            revision,
            ..new
        };
        state.publish();
        result
    }

    /// Opens the way to a new audio thread and closes the one before. The end already holds
    /// the current state.
    pub(crate) fn connect(&self) -> Output<Assigned> {
        let mut state = self.state();
        let (input, output) = TripleBuffer::new(&state.assigned()).split();
        state.audio = Some(input);
        output
    }
}

fn read(text: &str) -> Result<State, LoadError> {
    let value: Value = serde_json::from_str(text).map_err(|_| LoadError::Damaged)?;
    let format = value["format"].as_u64().ok_or(LoadError::Damaged)?;
    if format > FORMAT {
        return Err(LoadError::TooNew);
    }
    let all = value["assignments"].as_array().ok_or(LoadError::Damaged)?;
    let shapes = value["lfo_shapes"].as_array().ok_or(LoadError::Damaged)?;
    let mut state = State::default();
    for a in all {
        match assignment(a) {
            Some(known) if state.assignments.len() < MAX_ROUTES => state.assignments.push(known),
            _ => state.unknown.push(a.clone()),
        }
    }
    let number = |v: &Value| v.as_f64().map_or(0.0, |v| v as f32);
    for (to, from) in state.shapes.iter_mut().zip(shapes) {
        let points = from.as_array().ok_or(LoadError::Damaged)?;
        let points: Vec<_> = points
            .iter()
            .map(|p| LfoPoint {
                x: number(&p[0]),
                y: number(&p[1]),
                bend: number(&p[2]),
            })
            .collect();
        *to = LfoShape::new(&points);
    }
    Ok(state)
}

/// Reads one assignment; nothing if this version does not know what it is about.
fn assignment(value: &Value) -> Option<Assignment> {
    let source = value["source"].as_str()?;
    let target = value["target"].as_str()?;
    let depth = value["depth"].as_f64()? as f32;
    let find = |key: &str| ModSource::all().find(|s| source_key(*s) == key);
    let via = &value["via"];
    let curve = value["curve"].as_f64().unwrap_or_default() as f32;
    Some(Assignment {
        source: find(source)?,
        via: if via.is_null() {
            None
        } else {
            // Without it, the knob would move further than it should.
            Some(find(via.as_str()?)?)
        },
        curve: curve.clamp(-1.0, 1.0),
        target: ParamId::all().find(|t| t.part().is_some() && t.spec().key == target)?,
        depth: depth.clamp(-1.0, 1.0),
        bipolar: value["bipolar"].as_bool()?,
        enabled: value["on"].as_bool()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUTOFF: ParamId = ParamId::FILTER_CUTOFF;

    #[test]
    fn a_saved_matrix_comes_back() {
        let m = ModMatrix::default();
        assert_eq!(m.save(), None, "nothing to save at the start");
        for source in ModSource::all() {
            assert!(m.assign(source, CUTOFF));
        }
        m.edit(|all| {
            all[1].depth = -0.7;
            all[2].enabled = false;
            all[3].via = Some(ModSource::Wheel);
            all[4].curve = -0.5;
        });
        m.set_shape(3, LfoShape::ready_made(4));
        let text = m.save().unwrap();
        let other = ModMatrix::default();
        assert_eq!(other.load(Some(&text)), Ok(()));
        assert_eq!(other.assignments(), m.assignments());
        assert_eq!(other.shape(3), LfoShape::ready_made(4));
        assert_eq!(other.save().unwrap(), text);
        assert_eq!(other.load(None), Ok(()));
        assert!(other.assignments().is_empty() && other.save().is_none());
    }

    #[test]
    fn names_in_saved_sounds_stay() {
        let keys: Vec<_> = ModSource::all().map(source_key).collect();
        let all = "env_1 env_2 env_3 env_4 lfo_1 lfo_2 lfo_3 lfo_4 lfo_5 lfo_6 lfo_7 lfo_8 \
                   lfo_9 lfo_10 velocity note mod_wheel aftertouch random macro_1 macro_2 macro_3 macro_4 macro_5 \
                   macro_6 macro_7 macro_8";
        assert_eq!(keys.join(" "), all);
    }

    #[test]
    fn what_a_newer_version_saved_is_not_lost() {
        let m = ModMatrix::default();
        let newer = r#"{"format":2,"more":[]}"#;
        assert_eq!(m.load(Some(newer)), Err(LoadError::TooNew));
        assert_eq!(m.save().as_deref(), Some(newer));
        m.assign(ModSource::Velocity, CUTOFF);
        assert_ne!(m.save().as_deref(), Some(newer));

        let text = r#"{"format":1,"lfo_shapes":[],"assignments":[
            {"source":"dice","target":"filter_cutoff","depth":1,"bipolar":true,"on":true},
            {"source":"note","via":"foot","target":"filter_cutoff","depth":1,"bipolar":true,"on":true},
            {"source":"note","target":"filter_cutoff","depth":9,"bipolar":true,"on":true}]}"#;
        assert_eq!(m.load(Some(text)), Ok(()));
        assert_eq!(m.assignments().len(), 1);
        assert_eq!(m.assignments()[0].depth, 1.0);
        let saved = m.save().unwrap();
        assert!(saved.contains("dice") && saved.contains("foot"));
        for damaged in ["", "[]", "{}", r#"{"format":1}"#] {
            assert_eq!(m.load(Some(damaged)), Err(LoadError::Damaged));
        }
    }

    #[test]
    fn there_is_a_limit_and_knobs_that_cannot_move() {
        let m = ModMatrix::default();
        assert!(m.assign(ModSource::Note, CUTOFF) && m.assign(ModSource::Note, CUTOFF));
        assert_eq!(m.assignments().len(), 1, "not twice");
        m.edit(|all| all[0].enabled = false);
        assert!(m.assign(ModSource::Note, CUTOFF) && m.assignments()[0].enabled);
        m.assign(ModSource::Note, ParamId::SUB_ENABLED);
        assert_eq!(m.assignments().len(), 1);
        let targets = ParamId::all().filter(|t| t.part().is_some());
        let results: Vec<_> = targets.map(|t| m.assign(ModSource::Velocity, t)).collect();
        assert!(results.contains(&true));
        m.edit(|all| *all = vec![Assignment::new(ModSource::Note, CUTOFF); 80]);
        assert_eq!(m.assignments().len(), MAX_ROUTES);
        assert!(!m.assign(ModSource::Velocity, CUTOFF));
    }

    #[test]
    fn the_audio_thread_gets_active_ones_sorted_by_target() {
        let m = ModMatrix::default();
        let mut audio = m.connect();
        for (source, target) in [
            (ModSource::Note, CUTOFF),
            (ModSource::Velocity, ParamId::SUB_LEVEL),
            (ModSource::Velocity, CUTOFF),
        ] {
            m.assign(source, target);
        }
        let targets = |audio: &mut Output<Assigned>| -> Vec<_> {
            audio
                .read()
                .active
                .iter()
                .flatten()
                .map(|a| a.target)
                .collect()
        };
        assert_eq!(targets(&mut audio), [ParamId::SUB_LEVEL, CUTOFF, CUTOFF]);
        m.edit(|all| all[0].enabled = false);
        assert_eq!(targets(&mut audio), [ParamId::SUB_LEVEL, CUTOFF]);
    }
}
