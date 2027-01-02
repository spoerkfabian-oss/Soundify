//! What the app remembers for its next start, apart from the sound.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::audio::{OutputDevice, OutputWish};

/// The settings. Anything missing or damaged in the file gets its default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Let the profiler Timesaver watch the app while it is open.
    pub timesaver: bool,
    /// The system draws the title bar and not the app.
    pub system_frame: bool,
    /// Width and height of the window when it was closed last, in points of the system.
    pub window: Option<(u32, u32)>,
    /// Where the sound goes.
    pub output: OutputWish,
    /// Most notes at a time. `None` for as many as there can be.
    pub voices: Option<usize>,
    /// Listen to MIDI keyboards.
    pub midi: bool,
    /// Names of the MIDI keyboards that are not wanted.
    pub midi_off: Vec<String>,
    /// The only MIDI channel to listen to, 1 to 16.
    pub midi_channel: Option<u8>,
    /// Which MIDI controls turn which knobs: numbers and keys of parameters.
    pub midi_knobs: BTreeMap<u8, String>,
    /// Name of the touch of MIDI keyboards.
    pub touch: String,
    /// The mod wheel makes a vibrato.
    pub vibrato: bool,
    /// Show waves flat and not as a landscape when the app starts.
    pub flat_waves: bool,
    /// Explain controls when the mouse rests on them.
    pub hints: bool,
    /// Look for updates when the app starts.
    pub updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            timesaver: true,
            system_frame: false,
            window: None,
            output: OutputWish::default(),
            voices: None,
            midi: true,
            midi_off: Vec::new(),
            midi_channel: None,
            midi_knobs: BTreeMap::new(),
            touch: String::new(),
            vibrato: true,
            flat_waves: false,
            hints: true,
            updates: true,
        }
    }
}

/// The real one has less than a kilobyte.
const MAX_FILE: u64 = 1_000_000;

impl Settings {
    /// Reads a file. Without one, everything has its default.
    pub fn load(file: &Path) -> Self {
        let text = soundify_files::read_within(file, MAX_FILE);
        let text = text.ok().flatten().unwrap_or_default();
        let value: Value = serde_json::from_slice(&text).unwrap_or_default();
        let default = Self::default();
        let switch = |name: &str, default| value[name].as_bool().unwrap_or(default);
        let number = |v: &Value| u32::try_from(v.as_u64()?).ok();
        let text = |v: &Value| v.as_str().map(str::to_owned);
        let side = |i: usize| number(&value["window_size"][i]);
        let connected = value["midi_knobs"].as_object().into_iter().flatten();
        let names = value["midi_off"].as_array().into_iter().flatten();
        Self {
            timesaver: switch("timesaver", default.timesaver),
            system_frame: switch("system_frame", default.system_frame),
            window: side(0).zip(side(1)),
            output: OutputWish {
                device: text(&value["output"])
                    .zip(text(&value["output_name"]))
                    .map(|(id, name)| OutputDevice { id, name }),
                sample_rate: number(&value["sample_rate"]).filter(|r| *r > 0),
                block: number(&value["block"]).filter(|b| *b > 0),
            },
            voices: number(&value["voices"]).map(|v| v as usize),
            midi: switch("midi", default.midi),
            midi_off: names.filter_map(text).collect(),
            midi_channel: number(&value["midi_channel"])
                .and_then(|c| u8::try_from(c).ok())
                .filter(|c| (1..=16).contains(c)),
            midi_knobs: connected
                .filter_map(|(cc, key)| Some((cc.parse().ok()?, text(key)?)))
                .collect(),
            touch: text(&value["touch"]).unwrap_or_default(),
            vibrato: switch("vibrato", default.vibrato),
            flat_waves: switch("flat_waves", default.flat_waves),
            hints: switch("hints", default.hints),
            updates: switch("updates", default.updates),
        }
    }

    /// Writes the file and creates its folder.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let entries = json!({
            "timesaver": self.timesaver,
            "system_frame": self.system_frame,
            "window_size": self.window,
            "output": self.output.device.as_ref().map(|d| &d.id),
            "output_name": self.output.device.as_ref().map(|d| &d.name),
            "sample_rate": self.output.sample_rate,
            "block": self.output.block,
            "voices": self.voices,
            "midi": self.midi,
            "midi_off": self.midi_off,
            "midi_channel": self.midi_channel,
            "midi_knobs": self.midi_knobs,
            "touch": self.touch,
            "vibrato": self.vibrato,
            "flat_waves": self.flat_waves,
            "hints": self.hints,
            "updates": self.updates,
        });
        soundify_files::write_whole(file, &format!("{entries:#}\n"))
    }
}

/// Where the settings of this user are. None without a home folder.
pub fn default_file() -> Option<PathBuf> {
    Some(soundify_files::settings_folder()?.join("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_restart_and_a_damaged_file() {
        let folder = std::env::temp_dir().join(format!("soundify-settings-{}", std::process::id()));
        let file = folder.join("new").join("settings.json");
        assert_eq!(Settings::load(&file), Settings::default());
        let off = Settings {
            timesaver: false,
            system_frame: true,
            window: Some((1500, 900)),
            output: OutputWish {
                device: Some(OutputDevice {
                    id: "alsa:hw:0".into(),
                    name: "Box".into(),
                }),
                sample_rate: Some(96_000),
                block: Some(128),
            },
            voices: Some(8),
            midi: false,
            midi_off: vec!["Keys".into(), "Pads \"2\"".into()],
            midi_channel: Some(16),
            midi_knobs: BTreeMap::from([(1, "a".into()), (74, "b".into())]),
            touch: "Heavy".into(),
            vibrato: false,
            flat_waves: true,
            hints: false,
            updates: false,
        };
        off.save(&file).unwrap();
        assert_eq!(Settings::load(&file), off);
        for damaged in [
            "",
            "{",
            "[1]",
            r#"{"timesaver": 3, "window_size": [1, -2], "midi_channel": 99, "voices": "a", "midi_off": 5, "midi_knobs": {"300": "a", "x": "b", "7": 1}, "block": 0}"#,
        ] {
            std::fs::write(&file, damaged).unwrap();
            assert_eq!(Settings::load(&file), Settings::default());
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
