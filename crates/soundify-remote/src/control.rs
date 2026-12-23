//! The commands and what they do to a sound.

use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{json, Map, Value};
use soundify_model::{
    OscParam, Oscillator, OwnTable, ParamAccess, ParamId, ParamStore, SharedState,
};

use crate::player::Player;

/// Longest phrase in seconds.
pub const LONGEST_PHRASE: f32 = 120.0;
/// Most notes in a phrase.
pub const MOST_NOTES: usize = 4096;

/// A note of a phrase.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Note {
    /// MIDI key, 60 is C4.
    pub key: u8,
    /// Seconds from the start of the phrase.
    pub start: f32,
    /// Seconds.
    pub length: f32,
    /// 0 to 1.
    pub velocity: f32,
}

impl Note {
    /// As it is sent to the app.
    pub fn to_json(&self) -> Value {
        json!({"key": self.key, "start": self.start, "length": self.length, "velocity": self.velocity})
    }

    fn from_json(value: &Value) -> Option<Self> {
        let number = |name: &str| value[name].as_f64().map(|n| n as f32);
        let within = |n: f32| (0.0..=LONGEST_PHRASE).contains(&n);
        let note = Self {
            key: u8::try_from(value["key"].as_u64()?).ok()?,
            start: number("start").filter(|n| within(*n))?,
            length: number("length").filter(|n| within(*n))?,
            velocity: number("velocity").filter(|v| (0.0..=1.0).contains(v))?,
        };
        (note.key < 128 && within(note.start + note.length)).then_some(note)
    }
}

/// A sound that takes commands: the one in the app, or one without a window.
#[derive(Debug)]
pub struct Control {
    params: Arc<ParamStore>,
    shared: Arc<SharedState>,
    player: Mutex<Option<Player>>,
}

impl Control {
    /// Controls these parameters and this state.
    pub fn new(params: Arc<ParamStore>, shared: Arc<SharedState>) -> Self {
        Self {
            params,
            shared,
            player: Mutex::default(),
        }
    }

    /// Runs one command: `{"cmd": "get"}` (with `"tables": true` also the own wavetables),
    /// `set` with `params` (knob positions by key), `set_table` with `oscillator` and
    /// `table`, `play` with `notes`, `stop`. A command that fails has changed nothing.
    pub fn run(&self, command: &Value) -> Result<Value, String> {
        match command["cmd"].as_str() {
            Some("get") => Ok(self.get(command["tables"] == true)),
            Some("set") => self.set(command["params"].as_object()),
            Some("set_table") => self.set_table(command),
            Some("play") => self.play(command["notes"].as_array()),
            Some("stop") => {
                self.replace_player(None);
                Ok(json!({}))
            }
            _ => Err("this version of Soundify does not know the command".into()),
        }
    }

    fn get(&self, with_tables: bool) -> Value {
        let params: Map<String, Value> = ParamId::all()
            .map(|id| (id.spec().key.clone(), self.params.get(id).into()))
            .collect();
        let tables = self.shared.own_tables();
        let names = [0, 1].map(|i| tables.get(i).map(|t| t.name().to_owned()));
        let mut answer =
            json!({"params": params, "table_names": names, "voices": self.shared.voices()});
        if with_tables {
            answer["tables"] = json!([0, 1].map(|i| tables.get(i).map(|t| t.to_text())));
        }
        answer
    }

    fn set(&self, params: Option<&Map<String, Value>>) -> Result<Value, String> {
        let positions = params
            .ok_or("no params")?
            .iter()
            .map(|(key, value)| {
                let id = ParamId::all()
                    .find(|id| id.spec().key == *key)
                    .ok_or(format!("there is no parameter '{key}'"))?;
                let position = value
                    .as_f64()
                    .filter(|p| (0.0..=1.0).contains(p))
                    .ok_or(format!("'{key}' needs a knob position from 0 to 1"))?;
                Ok((id, position as f32))
            })
            .collect::<Result<Vec<_>, String>>()?;
        for (id, position) in positions {
            self.params.change(id, position);
        }
        Ok(json!({}))
    }

    fn set_table(&self, command: &Value) -> Result<Value, String> {
        let (which, oscillator) = match command["oscillator"].as_u64() {
            Some(0) => (0, Oscillator::A),
            Some(1) => (1, Oscillator::B),
            _ => return Err("no such oscillator".into()),
        };
        let text = command["table"].as_str().ok_or("no table")?;
        let table = OwnTable::from_text(text).map_err(|e| e.to_string())?;
        self.shared.own_tables().set(which, Some(Arc::new(table)));
        let own = ParamId::osc(oscillator, OscParam::OwnTable);
        self.params.change(own, 1.0);
        Ok(json!({}))
    }

    fn play(&self, notes: Option<&Vec<Value>>) -> Result<Value, String> {
        let notes = notes
            .filter(|n| n.len() <= MOST_NOTES)
            .and_then(|n| n.iter().map(Note::from_json).collect::<Option<Vec<_>>>())
            .ok_or("these notes cannot be played")?;
        // The old phrase first, or its keys would come up into the new one.
        self.replace_player(None);
        let player = Player::start(self.shared.clone(), &notes).map_err(|e| e.to_string())?;
        self.replace_player(Some(player));
        Ok(json!({}))
    }

    fn replace_player(&self, player: Option<Player>) {
        *self.player.lock().unwrap_or_else(PoisonError::into_inner) = player;
    }
}
