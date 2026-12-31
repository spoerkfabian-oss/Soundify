//! Shows a folder in the file manager of the system.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

/// Creates the folder if there is none and opens it.
pub fn show_folder(folder: &Path) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let program = if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let mut child = Command::new(program)
        .arg(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Waits elsewhere, or the finished program would stay in the list of the system.
    std::thread::spawn(move || child.wait());
    Ok(())
}
