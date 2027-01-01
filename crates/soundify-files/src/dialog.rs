//! The system's windows for opening and saving files. They run on a thread of their own, so
//! the interface keeps moving behind them.

use std::thread::JoinHandle;

use crate::midi_file::{read_midi, MidiError, MidiTrack};
use crate::wav::{read, read_recording, write, WavError, WavRecording, WavSound};

/// A result that arrives later.
#[derive(Debug)]
pub struct Pending<T>(JoinHandle<Option<T>>);

impl<T: Send + 'static> Pending<T> {
    fn start(job: &'static str, work: impl FnOnce() -> Option<T> + Send + 'static) -> Self {
        Self(std::thread::spawn(move || {
            soundify_profiling::register_thread(job);
            work()
        }))
    }

    /// False while the user is still choosing.
    pub fn is_done(&self) -> bool {
        self.0.is_finished()
    }

    /// The result, or `None` if the user cancelled. Waits if it is not done.
    pub fn finish(self) -> Option<T> {
        // If the system's window crashed, that counts as cancelled.
        self.0.join().ok().flatten()
    }
}

/// Lets the user choose a sound file and reads it.
pub fn choose_and_read() -> Pending<Result<WavSound, WavError>> {
    Pending::start("Import a wavetable", || {
        let path = open_dialog("Import a wavetable").pick_file()?;
        soundify_profiling::zone!("Read sound file");
        Some(read(&path))
    })
}

/// Lets the user choose a sound file and reads up to `seconds` of it. `prepare` runs behind the
/// interface too.
pub fn choose_recording<T: Send + 'static>(
    seconds: f32,
    prepare: impl FnOnce(WavRecording) -> T + Send + 'static,
) -> Pending<Result<T, WavError>> {
    Pending::start("Import a recording", move || {
        let path = open_dialog("Choose a recording").pick_file()?;
        let recording = {
            soundify_profiling::zone!("Read sound file");
            read_recording(&path, seconds)
        };
        soundify_profiling::zone!("Prepare recording");
        Some(recording.map(prepare))
    })
}

/// Lets the user choose an instrument.
pub fn choose_sfz() -> Pending<std::path::PathBuf> {
    Pending::start("Open an instrument", || {
        rfd::FileDialog::new()
            .set_title("Open an instrument")
            .add_filter("SFZ instruments", &["sfz", "SFZ"])
            .pick_file()
    })
}

/// Lets the user choose a MIDI file and reads its notes.
pub fn choose_midi() -> Pending<Result<Vec<MidiTrack>, MidiError>> {
    Pending::start("Import a MIDI file", || {
        let path = rfd::FileDialog::new()
            .set_title("Import a MIDI file")
            .add_filter("MIDI files", &["mid", "MID", "midi", "MIDI"])
            .pick_file()?;
        soundify_profiling::zone!("Read MIDI file");
        Some(read_midi(&path))
    })
}

/// Lets the user choose where to save `samples` as a WAV file with one channel, and writes
/// it. `name` is the suggested file name without its ending.
pub fn choose_and_write(name: &str, samples: Vec<f32>) -> Pending<Result<(), WavError>> {
    /// For single cycles the rate means nothing; this one is the most common.
    const RATE: u32 = 44_100;
    let name = format!("{}.wav", file_name(name));
    Pending::start("Export a wavetable", move || {
        let mut path = rfd::FileDialog::new()
            .set_title("Save as a WAV file")
            .add_filter("WAV files", &["wav"])
            .set_file_name(name)
            .save_file()?;
        if path.extension().is_none() {
            path.set_extension("wav");
        }
        soundify_profiling::zone!("Write sound file");
        Some(write(&path, RATE, 1, samples))
    })
}

/// Endings of the files that can be read; some systems tell capitals apart.
const SOUND_FILES: [&str; 14] = [
    "wav", "WAV", "aif", "AIF", "aiff", "AIFF", "aifc", "AIFC", "flac", "FLAC", "mp3", "MP3",
    "ogg", "OGG",
];

fn open_dialog(title: &str) -> rfd::FileDialog {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter("Sound files", &SOUND_FILES)
}

/// `name` without characters that file systems refuse.
pub fn file_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    match clean.trim_matches([' ', '.']) {
        "" => "Wavetable".to_owned(),
        clean if is_device(clean) => format!("_{clean}"),
        clean => clean.to_owned(),
    }
}

/// Windows keeps some names for devices, whatever follows a dot.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    let numbered = |s: &str| s.len() == 1 && s != "0" && s.chars().all(|c| c.is_ascii_digit());
    ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || ["COM", "LPT"]
            .iter()
            .any(|d| stem.strip_prefix(d).is_some_and(numbered))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggested_names_are_allowed_everywhere() {
        assert_eq!(file_name("Saw 1"), "Saw 1");
        assert_eq!(file_name("../a:b\n"), "-a-b-");
        assert_eq!(file_name(" .. "), "Wavetable");
    }

    #[test]
    fn results_arrive_and_cancelling_is_noticed() {
        assert_eq!(Pending::start("a", || Some(3)).finish(), Some(3));
        assert_eq!(Pending::<i32>::start("b", || None).finish(), None);
        let slow = Pending::start("c", || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            Some(())
        });
        assert!(!slow.is_done());
    }
}
