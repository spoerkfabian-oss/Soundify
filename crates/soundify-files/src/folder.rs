//! Where Soundify keeps what it remembers on this computer.

use std::path::PathBuf;

/// The folder for settings of this user. None without a home folder. It may not exist yet.
pub fn settings_folder() -> Option<PathBuf> {
    let folder = |name| {
        let path = std::env::var_os(name).map(PathBuf::from);
        path.filter(|p| p.is_absolute())
    };
    let base = if cfg!(windows) {
        folder("APPDATA")
    } else {
        folder("XDG_CONFIG_HOME").or_else(|| folder("HOME").map(|home| home.join(".config")))
    };
    base.map(|b| b.join("soundify"))
}
