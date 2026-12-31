//! The commands and what they do to a sound.

use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{json, Map, Value};
use soundify_dsp::CLIP_COUNT;
use soundify_model::{
    ClipStore, ModMatrix, OscParam, Oscillator, OwnTable, ParamAccess, ParamId, ParamStore,
    SharedState,
};

use crate::player::Player;

/// Longest phrase in seconds.
pub const LONGEST_PHRASE: f32 = 120.0;
/// Most notes in a phrase.
pub const MOST_NOTES: usize = 4096;

/// Quarter notes per minute that the app takes.
pub const TEMPO_RANGE: std::ops::RangeInclusive<f64> = 20.0..=400.0;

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
    /// `table`, `set_modulation` with `matrix` (as [`ModMatrix::save`] gives it) or `tempo`
    /// or both, `set_clips` with `clips` (as [`ClipStore::save`] gives them; without, all
    /// patterns are emptied), `play` with `notes`, `stop`. A command that fails has changed
    /// nothing.
    pub fn run(&self, command: &Value) -> Result<Value, String> {
        match command["cmd"].as_str() {
            Some("get") => Ok(self.get(command["tables"] == true)),
            Some("set") => self.set(command["params"].as_object()),
            Some("set_table") => self.set_table(command),
            Some("set_modulation") => self.set_modulation(command),
            Some("set_clips") => self.set_clips(command),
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
        let names = Oscillator::ALL.map(|o| tables.get(o as usize).map(|t| t.name().to_owned()));
        let samples = self.shared.own_samples();
        let recordings =
            Oscillator::ALL.map(|o| samples.get(o as usize).map(|s| s.name().to_owned()));
        let instruments = self.shared.instruments();
        let instruments = Oscillator::ALL.map(|o| instruments.choice(o as usize).map(|i| i.name));
        let mut answer = json!({
            "params": params,
            "table_names": names,
            "sample_names": recordings,
            "instrument_names": instruments,
            "room": self.shared.room().get().name(),
            "voices": self.shared.voices(),
            "matrix": self.shared.matrix().save(),
            "tempo": self.shared.tempo(),
            "clips": self.shared.clips().save(),
        });
        if with_tables {
            answer["tables"] =
                json!(Oscillator::ALL.map(|o| tables.get(o as usize).map(|t| t.to_text())));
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
        let which = command["oscillator"].as_u64();
        let oscillator = *Oscillator::ALL
            .iter()
            .find(|o| which == Some(**o as u64))
            .ok_or("no such oscillator")?;
        let text = command["table"].as_str().ok_or("no table")?;
        let table = OwnTable::from_text(text).map_err(|e| e.to_string())?;
        self.shared
            .own_tables()
            .set(oscillator as usize, Some(Arc::new(table)));
        let own = ParamId::osc(oscillator, OscParam::OwnTable);
        self.params.change(own, 1.0);
        Ok(json!({}))
    }

    fn set_clips(&self, command: &Value) -> Result<Value, String> {
        let text = command.get("clips").filter(|c| !c.is_null());
        let text = text.map(|c| c.as_str().ok_or("clips must be a text"));
        let text = text.transpose()?;
        let clips = ClipStore::default();
        clips.load(text).map_err(|e| e.to_string())?;
        for which in 0..CLIP_COUNT {
            self.shared.clips().set(which, clips.get(which));
        }
        Ok(json!({}))
    }

    fn set_modulation(&self, command: &Value) -> Result<Value, String> {
        let tempo = match command.get("tempo") {
            None => None,
            Some(tempo) => {
                let tempo = tempo.as_f64().filter(|t| TEMPO_RANGE.contains(t));
                Some(tempo.ok_or("the tempo must be 20 to 400")? as f32)
            }
        };
        if let Some(matrix) = command.get("matrix") {
            let text = matrix.as_str();
            if text.is_none() && !matrix.is_null() {
                return Err("the matrix must be a text".into());
            }
            // A matrix that cannot be read would replace the one there.
            let load = |matrix: &ModMatrix| matrix.load(text).map_err(|e| e.to_string());
            load(&ModMatrix::default())?;
            load(self.shared.matrix())?;
        }
        if let Some(tempo) = tempo {
            self.shared.set_tempo(tempo);
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use soundify_dsp::ModSource;

    #[test]
    fn patterns_can_be_read_and_exchanged() {
        let shared = Arc::new(SharedState::default());
        let control = Control::new(Arc::default(), shared.clone());
        let text = r#"{"format":1,"clips":[null,{"beats":2,"notes":[[0,1,60,1,1]]}]}"#;
        let run = |clips: Value| control.run(&json!({"cmd": "set_clips", "clips": clips}));
        assert!(run(json!(text)).is_ok() && shared.clips().has_notes(1));
        let saved = control.run(&json!({"cmd": "get"})).unwrap()["clips"].clone();
        assert!(run(json!("?")).is_err() && run(json!(3)).is_err());
        assert_eq!(json!(shared.clips().save()), saved, "nothing has changed");
        assert!(run(Value::Null).is_ok() && shared.clips().save().is_none());
        assert!(run(saved.clone()).is_ok());
        assert_eq!(json!(shared.clips().save()), saved);
    }

    #[test]
    fn a_wrong_modulation_changes_nothing() {
        let shared = Arc::new(SharedState::default());
        let control = Control::new(Arc::default(), shared.clone());
        shared.matrix().assign(ModSource::Velocity, ParamId::MASTER);
        let kept = shared.matrix().save();
        for wrong in [
            json!({"cmd": "set_modulation", "tempo": 90, "matrix": "{"}),
            json!({"cmd": "set_modulation", "tempo": 90, "matrix": 1}),
            json!({"cmd": "set_modulation", "tempo": 0, "matrix": null}),
        ] {
            assert!(control.run(&wrong).is_err(), "{wrong}");
            assert_eq!(shared.matrix().save(), kept);
            assert_eq!(shared.tempo(), SharedState::default().tempo());
        }
        let empty = json!({"cmd": "set_modulation", "tempo": 90, "matrix": null});
        control.run(&empty).unwrap();
        assert!(shared.matrix().assignments().is_empty());
        assert_eq!(shared.tempo(), 90.0);
    }
}
