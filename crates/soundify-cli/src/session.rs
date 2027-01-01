//! The sound that the commands work on: the one in the running app, otherwise one of our own.

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{bail, Result};
use serde_json::{json, Value};
use soundify_model::{
    ClipStore, ModMatrix, Oscillator, OwnTable, ParamId, ParamStore, SharedState,
};
use soundify_remote::{default_file, send, Control, RemoteError};

/// Knob positions, own wavetables, modulation and patterns of a sound at one moment.
#[derive(Debug, Clone)]
pub struct Sound {
    /// In the order of [`ParamId::all`].
    pub positions: Vec<f32>,
    /// As text, by oscillator.
    pub tables: [Option<String>; Oscillator::ALL.len()],
    /// The modulation matrix as text; nothing if it is empty.
    pub matrix: Option<String>,
    /// Quarter notes per minute.
    pub tempo: f32,
    /// The patterns of the sequencer as text; nothing if there are none.
    pub clips: Option<String>,
}

/// Without the digits that only come from the shorter number format of the engine.
pub fn short(value: f32) -> f64 {
    (f64::from(value) * 10_000.0).round() / 10_000.0
}

impl Sound {
    /// Knob position of a parameter.
    pub fn position(&self, id: ParamId) -> f32 {
        self.positions[id.index()]
    }

    /// The own wavetable of an oscillator.
    pub fn table(&self, which: usize) -> Result<Option<OwnTable>> {
        let text = self.tables[which].as_deref();
        Ok(text.map(OwnTable::from_text).transpose()?)
    }

    /// The modulation matrix, as a copy that changes nothing in the app.
    pub fn matrix(&self) -> Result<ModMatrix> {
        let matrix = ModMatrix::default();
        matrix.load(self.matrix.as_deref())?;
        Ok(matrix)
    }

    /// The patterns of the sequencer, as a copy that changes nothing in the app.
    pub fn clips(&self) -> Result<ClipStore> {
        let clips = ClipStore::default();
        clips.load(self.clips.as_deref())?;
        Ok(clips)
    }
}

fn start_sound() -> Control {
    Control::new(
        Arc::new(ParamStore::default()),
        Arc::new(SharedState::default()),
    )
}

/// Access to the sound.
pub struct Session {
    file: PathBuf,
    own: Control,
    /// `own` was changed and the app does not know it yet.
    waits: Cell<bool>,
    /// The program goes on after this command, so changes to `own` are worth something.
    lasting: bool,
}

impl Session {
    /// For a single command.
    pub fn single() -> Self {
        Self::new(default_file(), false)
    }

    /// For many commands in a row.
    pub fn lasting() -> Self {
        Self::new(default_file(), true)
    }

    /// Looks for the app in `file`.
    pub fn new(file: PathBuf, lasting: bool) -> Self {
        Self {
            file,
            own: start_sound(),
            waits: Cell::new(false),
            lasting,
        }
    }

    /// Is the app there?
    pub fn app_is_open(&self) -> bool {
        send(&self.file, json!({"cmd": "get"})).is_ok()
    }

    /// The current sound.
    pub fn sound(&self) -> Result<Sound> {
        let answer = self.read(json!({"cmd": "get", "tables": true}))?;
        Ok(Self::parse(&answer))
    }

    fn parse(answer: &Value) -> Sound {
        let position = |id: ParamId| {
            let spec = id.spec();
            // An app of another version may not have the parameter.
            let position = answer["params"][&spec.key].as_f64();
            position.map_or(spec.default, |p| p as f32)
        };
        Sound {
            positions: ParamId::all().map(position).collect(),
            tables: Oscillator::ALL
                .map(|o| answer["tables"][o as usize].as_str().map(str::to_owned)),
            matrix: answer["matrix"].as_str().map(str::to_owned),
            tempo: answer["tempo"]
                .as_f64()
                .map_or_else(|| SharedState::default().tempo(), |t| t as f32),
            clips: answer["clips"].as_str().map(str::to_owned),
        }
    }

    /// State of the app, or `None` without one.
    pub fn app_state(&self) -> Result<Option<Value>> {
        match send(&self.file, json!({"cmd": "get"})) {
            Ok(state) => Ok(Some(state)),
            Err(RemoteError::NotRunning) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn read(&self, command: Value) -> Result<Value> {
        match send(&self.file, command.clone()) {
            Err(RemoteError::NotRunning) => self.own.run(&command).map_err(anyhow::Error::msg),
            answer => Ok(answer?),
        }
    }

    /// Runs a command that changes the sound. Returns where it was changed.
    pub fn change(&self, command: Value) -> Result<&'static str> {
        match send(&self.file, command.clone()) {
            Ok(_) => Ok("the open app"),
            Err(RemoteError::NotRunning) if self.lasting => {
                self.own.run(&command).map_err(anyhow::Error::msg)?;
                self.waits.set(true);
                Ok("this session only, because the app is not open")
            }
            Err(RemoteError::NotRunning) => {
                bail!("Soundify is not open, so the change would be lost: `soundify-cli open_app` first")
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Runs a command that needs loudspeakers.
    pub fn in_app(&self, command: Value) -> Result<Value> {
        match send(&self.file, command) {
            Err(RemoteError::NotRunning) => {
                bail!("Soundify is not open: use open_app first, or render to make a file")
            }
            answer => Ok(answer?),
        }
    }

    /// Is there a sound made without the app that the app does not have?
    pub fn has_unmoved_sound(&self) -> bool {
        self.waits.get()
    }

    /// Hands the sound made without the app over to it, if there is one.
    pub fn move_into_app(&mut self) -> Result<bool> {
        if !self.waits.get() {
            return Ok(false);
        }
        let own = self.own.run(&json!({"cmd": "get", "tables": true}));
        let answer = own.map_err(anyhow::Error::msg)?;
        let sound = Self::parse(&answer);
        for (which, table) in sound.tables.iter().enumerate() {
            if let Some(table) = table {
                self.in_app(json!({"cmd": "set_table", "oscillator": which, "table": table}))?;
            }
        }
        self.in_app(json!({"cmd": "set", "params": answer["params"]}))?;
        self.in_app(
            json!({"cmd": "set_modulation", "matrix": answer["matrix"], "tempo": answer["tempo"]}),
        )?;
        // Only if there are any: an older app does not know the command.
        if sound.clips.is_some() {
            self.in_app(json!({"cmd": "set_clips", "clips": sound.clips}))?;
        }
        // From now on the app has the sound; without it, a new one begins.
        self.own = start_sound();
        self.waits.set(false);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soundify_model::ParamAccess;
    use soundify_remote::Server;

    #[test]
    fn a_whole_sound_moves_into_the_app() {
        let folder = std::env::temp_dir().join(format!("soundify-move-{}", std::process::id()));
        let file = folder.join("remote.json");
        let mut session = Session::new(file.clone(), true);
        let table = OwnTable::from_recording("Mine", &[0.0, 1.0, 0.0, -1.0], 4);
        let matrix = json!({
            "format": 1,
            "assignments": [{"source": "lfo_1", "target": "master", "depth": 0.5, "bipolar": true, "on": true}],
            "lfo_shapes": [[[0, 0, 0], [1, 1, 0]]],
        });
        for command in [
            json!({"cmd": "set", "params": {"master": 0.25}}),
            json!({"cmd": "set_table", "oscillator": 1, "table": table.to_text()}),
            json!({"cmd": "set_modulation", "matrix": matrix.to_string(), "tempo": 90}),
            json!({"cmd": "set_clips", "clips": r#"{"format":1,"clips":[null,{"beats":2,"notes":[[0,1,60,1,1]]}]}"#}),
        ] {
            session.change(command).unwrap();
        }
        let params = Arc::new(ParamStore::default());
        let shared = Arc::new(SharedState::default());
        let control = Control::new(params.clone(), shared.clone());
        let server = Server::start(&file, control).unwrap();
        assert!(session.move_into_app().unwrap());
        assert_eq!(params.get(ParamId::MASTER), 0.25);
        assert_eq!(shared.own_tables().get(1).unwrap().name(), "Mine");
        assert_eq!(shared.matrix().assignments().len(), 1);
        assert_eq!(shared.matrix().shape(0).points().len(), 2);
        assert_eq!(shared.tempo(), 90.0);
        assert!(shared.clips().has_notes(1));
        assert!(!session.move_into_app().unwrap());
        drop(server);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
