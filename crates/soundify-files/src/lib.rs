//! Sound and MIDI files, instruments of many recordings, and the system's windows to choose them. Apart from `soundify-services`, so
//! that the plugin does not contain the app's sound output and updates.

mod aiff;
mod catalog;
mod decode;
mod dialog;
mod folder;
mod instrument;
mod limited;
mod midi_file;
mod preset_folder;
mod sfz;
mod show_folder;
mod wav;

pub use catalog::{
    instruments_folder, CatalogEntry, Download, Downloads, BUILT_IN, CATALOG, SFZ_NAME,
};
pub use dialog::{
    choose_and_read, choose_and_write, choose_midi, choose_recording, choose_sfz, file_name,
    Pending,
};
pub use folder::settings_folder;
pub use instrument::{load_instrument, InstrumentError};
pub use limited::read_within;
pub use midi_file::{read_midi, MidiError, MidiNote, MidiTrack};
pub use preset_folder::{read_preset, write_whole, PresetFile, PresetFolder};
pub use show_folder::show_folder;
pub use wav::{read, read_recording, write, WavError, WavRecording, WavSound, LONGEST_CYCLE};
