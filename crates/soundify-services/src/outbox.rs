//! Hands sounds over to Musiton: files in a folder that both programs know ("Send to Musiton",
//! version 1). Musiton collects them, also later if it is not open now.

use std::path::{Path, PathBuf};

use soundify_files::WavError;

/// More files of the same name than anybody has waiting.
const MOST_NAMES: usize = 1_000;

/// Why a sound could not be sent.
#[derive(Debug, thiserror::Error)]
pub enum SendError {
    /// Neither the folder for programs' data nor a home folder is known.
    #[error("this computer has no folder for the data of programs")]
    NoFolder,
    /// The system refused.
    #[error("cannot write into the folder for Musiton: {0}")]
    Io(#[from] std::io::Error),
    /// The file could not be written.
    #[error(transparent)]
    Wav(#[from] WavError),
    /// Every name is taken.
    #[error("too many sounds of this name wait for Musiton")]
    Full,
}

/// The folder that Musiton looks into. It may not exist yet.
pub fn musiton_folder() -> Result<PathBuf, SendError> {
    let folder = |name| {
        let path = std::env::var_os(name).map(PathBuf::from);
        path.filter(|p| p.is_absolute())
    };
    let base = if cfg!(windows) {
        folder("LOCALAPPDATA").map(|b| b.join("CreativeSuite").join("ToMusiton"))
    } else {
        let data = folder("XDG_DATA_HOME");
        let data = data.or_else(|| folder("HOME").map(|home| home.join(".local/share")));
        data.map(|b| b.join("creative-suite").join("to-musiton"))
    };
    base.ok_or(SendError::NoFolder)
}

/// Writes left and right into `folder` as `Soundify - <name>.wav`, or with a number behind the
/// name if that is taken. The file gets its ending when it is complete. Returns where it is.
pub fn send(
    folder: &Path,
    name: &str,
    sample_rate: u32,
    samples: impl IntoIterator<Item = f32>,
) -> Result<PathBuf, SendError> {
    std::fs::create_dir_all(folder)?;
    let name = soundify_files::file_name(name);
    let (part, whole) = free_name(folder, &name)?;
    let written = soundify_files::write(&part, sample_rate, 2, samples)
        .map_err(SendError::from)
        .and_then(|()| Ok(std::fs::rename(&part, &whole)?));
    if written.is_err() {
        // Half a file helps nobody.
        let _ = std::fs::remove_file(&part);
    }
    written.map(|()| whole)
}

/// Creates the unfinished file, so that nobody else takes the name.
fn free_name(folder: &Path, name: &str) -> Result<(PathBuf, PathBuf), SendError> {
    for number in 1..=MOST_NAMES {
        let number = match number {
            1 => String::new(),
            n => format!(" {n}"),
        };
        let whole = folder.join(format!("Soundify - {name}{number}.wav"));
        let part = folder.join(format!("Soundify - {name}{number}.wav.part"));
        if whole.exists() {
            continue;
        }
        match std::fs::File::create_new(&part) {
            // Another one may have become complete just now.
            Ok(_) if whole.exists() => std::fs::remove_file(&part)?,
            Ok(_) => return Ok((part, whole)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    Err(SendError::Full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_overwritten_and_nothing_half_is_left() {
        let folder = std::env::temp_dir().join(format!("soundify-outbox-{}", std::process::id()));
        let send = |name: &str| send(&folder, name, 48_000, [0.5, -0.5]).unwrap();
        let first = send("Saw: C4");
        assert_eq!(first.file_name().unwrap(), "Soundify - Saw- C4.wav");
        assert_eq!(
            send("Saw: C4").file_name().unwrap(),
            "Soundify - Saw- C4 2.wav"
        );
        // Somebody is still writing the third one.
        std::fs::write(folder.join("Soundify - Saw- C4 3.wav.part"), "").unwrap();
        assert_eq!(
            send("Saw: C4").file_name().unwrap(),
            "Soundify - Saw- C4 4.wav"
        );
        let sound = soundify_files::read_recording(&first, 1.0).unwrap();
        assert_eq!(
            (sound.rate, &sound.frames[..]),
            (48_000, &[[0.5, -0.5]][..])
        );
        let files = std::fs::read_dir(&folder).unwrap().count();
        assert_eq!(files, 4);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
