//! What the app remembers for its next start, apart from the sound.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// Name of the entry in the file.
const TIMESAVER: &str = "timesaver";

/// The settings. Anything missing or damaged in the file gets its default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// Let the profiler Timesaver watch the app while it is open.
    pub timesaver: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { timesaver: true }
    }
}

impl Settings {
    /// Reads a file. Without one, everything has its default.
    pub fn load(file: &Path) -> Self {
        let text = std::fs::read(file).unwrap_or_default();
        let value: Value = serde_json::from_slice(&text).unwrap_or_default();
        let default = Self::default();
        Self {
            timesaver: value[TIMESAVER].as_bool().unwrap_or(default.timesaver),
        }
    }

    /// Writes the file and creates its folder.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(
            file,
            format!("{:#}\n", json!({ TIMESAVER: self.timesaver })),
        )
    }
}

/// Where the settings of this user are. None without a home folder.
pub fn default_file() -> Option<PathBuf> {
    let folder = |name| {
        let path = std::env::var_os(name).map(PathBuf::from);
        path.filter(|p| p.is_absolute())
    };
    let base = if cfg!(windows) {
        folder("APPDATA")
    } else {
        folder("XDG_CONFIG_HOME").or_else(|| folder("HOME").map(|home| home.join(".config")))
    };
    base.map(|b| b.join("soundify").join("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_restart_and_a_damaged_file() {
        let folder = std::env::temp_dir().join(format!("soundify-settings-{}", std::process::id()));
        let file = folder.join("new").join("settings.json");
        assert_eq!(Settings::load(&file), Settings { timesaver: true });
        let off = Settings { timesaver: false };
        off.save(&file).unwrap();
        assert_eq!(Settings::load(&file), off);
        for damaged in ["", "{", "[1]", r#"{"timesaver": 3}"#] {
            std::fs::write(&file, damaged).unwrap();
            assert_eq!(Settings::load(&file), Settings::default());
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
