//! Sound files and the system's windows to choose them. Apart from `soundify-services`, so
//! that the plugin does not contain the app's sound output and updates.

mod decode;
mod dialog;
mod folder;
mod wav;

pub use dialog::{choose_and_read, choose_and_write, choose_recording, Pending};
pub use folder::settings_folder;
pub use wav::{read, read_recording, write, WavError, WavRecording, WavSound, LONGEST_CYCLE};
