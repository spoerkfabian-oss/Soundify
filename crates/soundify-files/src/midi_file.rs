//! Reading the notes of MIDI files. Files come from anywhere, so nothing in them is trusted.

use std::path::Path;

use crate::limited::read_within;
use midly::{MetaMessage, MidiMessage, Smf, Timing, TrackEventKind};

/// Larger files are no MIDI files, or they contain hours of music.
const MAX_BYTES: u64 = 10_000_000;
/// More would not fit into the list to choose from.
const MAX_TRACKS: usize = 1_000;

/// Why a MIDI file cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum MidiError {
    /// The system refused.
    #[error("cannot open the file: {0}")]
    Io(#[from] std::io::Error),
    /// Not a MIDI file, or a damaged one.
    #[error("not a MIDI file that Soundify can read: {0}")]
    Format(#[from] midly::Error),
    /// More than [`MAX_BYTES`].
    #[error("the file is too large (more than 10 MB)")]
    TooLarge,
    /// Its times are film frames instead of beats.
    #[error("the file counts film frames instead of beats")]
    NoBeats,
    /// No notes in it.
    #[error("the file contains no notes")]
    Empty,
}

/// A note; times in quarter notes from the start of the file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MidiNote {
    /// When it begins.
    pub start: f64,
    /// How long it is held.
    pub length: f64,
    /// Its number, 0 to 127.
    pub note: u8,
    /// 0 to 1.
    pub velocity: f32,
}

/// The notes of one track on one channel.
#[derive(Debug, Clone, PartialEq)]
pub struct MidiTrack {
    /// As in the file, or its number.
    pub name: String,
    /// Sorted by their end.
    pub notes: Vec<MidiNote>,
}

/// Reads all tracks that contain notes.
pub fn read_midi(path: &Path) -> Result<Vec<MidiTrack>, MidiError> {
    tracks(&read_within(path, MAX_BYTES)?.ok_or(MidiError::TooLarge)?)
}

fn tracks(bytes: &[u8]) -> Result<Vec<MidiTrack>, MidiError> {
    // The library calculates wrongly with some damaged headers (`midly` 0.5.3), and panics if
    // overflows are checked. Nothing outside of the closure can be left half done.
    let parsed = std::panic::catch_unwind(|| Smf::parse(bytes));
    let file = parsed.map_err(|_| MidiError::NoBeats)??;
    let Timing::Metrical(per_beat) = file.header.timing else {
        return Err(MidiError::NoBeats);
    };
    let per_beat = f64::from(per_beat.as_int().max(1));
    let mut tracks = Vec::new();
    for (number, events) in file.tracks.iter().enumerate() {
        let mut name = format!("Track {}", number + 1);
        // Channels are parts of their own: files with a single track keep them apart so.
        let mut channels: [Vec<MidiNote>; 16] = Default::default();
        let mut down: [Option<(f64, f32)>; 16 * 128] = [None; 16 * 128];
        let mut ticks = 0_u64;
        for event in events {
            ticks += u64::from(event.delta.as_int());
            let now = ticks as f64 / per_beat;
            match event.kind {
                TrackEventKind::Meta(MetaMessage::TrackName(text)) => {
                    let text = String::from_utf8_lossy(text);
                    let text: String = text.chars().filter(|c| !c.is_control()).take(40).collect();
                    if !text.trim().is_empty() {
                        name = text.trim().to_owned();
                    }
                }
                TrackEventKind::Midi { channel, message } => {
                    let (note, velocity) = match message {
                        MidiMessage::NoteOn { key, vel } => (key.as_int(), vel.as_int()),
                        MidiMessage::NoteOff { key, .. } => (key.as_int(), 0),
                        _ => continue,
                    };
                    let channel = usize::from(channel.as_int());
                    let place = &mut down[channel * 128 + usize::from(note)];
                    // A note that is pressed again ends the one before.
                    if let Some((start, velocity)) = place.take() {
                        channels[channel].push(MidiNote {
                            start,
                            length: now - start,
                            note,
                            velocity,
                        });
                    }
                    if velocity > 0 {
                        *place = Some((now, f32::from(velocity) / 127.0));
                    }
                }
                _ => {}
            }
        }
        let used = channels.iter().filter(|c| !c.is_empty()).count();
        for (channel, notes) in channels.into_iter().enumerate() {
            if !notes.is_empty() && tracks.len() < MAX_TRACKS {
                let name = match used {
                    1 => name.clone(),
                    _ => format!("{name}, channel {}", channel + 1),
                };
                tracks.push(MidiTrack { name, notes });
            }
        }
    }
    if tracks.is_empty() {
        return Err(MidiError::Empty);
    }
    Ok(tracks)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with 96 ticks per quarter note.
    fn file(tracks: &[&[u8]]) -> Vec<u8> {
        let mut all = b"MThd\0\0\0\x06\0\x01\0".to_vec();
        all.extend([tracks.len() as u8, 0, 96]);
        for t in tracks {
            all.extend(b"MTrk\0\0\0");
            all.push(t.len() as u8 + 4);
            all.extend(*t);
            all.extend([0, 0xFF, 0x2F, 0]);
        }
        all
    }

    #[test]
    fn hostile_files_are_refused_or_cut() {
        let note = b"\0\x90\x40\x40\x60\x80\x40\0";
        let many = vec![&note[..]; 1];
        let mut bytes = file(&many);
        // Ticks per second in a way that no program writes.
        bytes[12] = 0x80;
        assert!(tracks(&bytes).is_err());
        let track = file(&many).split_off(14);
        let mut bytes = file(&many);
        (0..3000).for_each(|_| bytes.extend(&track));
        assert_eq!(tracks(&bytes).unwrap().len(), MAX_TRACKS);
    }

    #[test]
    fn notes_of_all_tracks_are_read() {
        let title = [0, 0xFF, 0x03, 4, b'B', b'a', b's', b's'];
        let mut bass = title.to_vec();
        // On at 0, again at 1 (velocity 0 ends too), off at 1.5.
        bass.extend([0, 0x90, 60, 127, 96, 60, 127, 48, 60, 0]);
        let two = [
            48, 0x91, 64, 64, 0, 0x92, 65, 64, 24, 0x81, 64, 0, 0, 0x82, 65, 0,
        ];
        let all = tracks(&file(&[&[], &bass, &two])).unwrap();
        let names: Vec<_> = all.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Bass", "Track 3, channel 2", "Track 3, channel 3"]);
        let note = |start, length| MidiNote {
            start,
            length,
            note: 60,
            velocity: 1.0,
        };
        assert_eq!(all[0].notes, [note(0.0, 1.0), note(1.0, 0.5)]);
        assert_eq!((all[1].notes[0].start, all[1].notes[0].length), (0.5, 0.25));
    }

    #[test]
    fn other_files_are_refused() {
        assert!(matches!(tracks(b"RIFF"), Err(MidiError::Format(_))));
        assert!(matches!(tracks(&[]), Err(MidiError::Format(_))));
        assert!(matches!(tracks(&file(&[&[]])), Err(MidiError::Empty)));
        let mut film = file(&[&[0, 0x90, 60, 127]]);
        film[12] = 0xE7;
        assert!(matches!(tracks(&film), Err(MidiError::NoBeats)));
        // Cut anywhere: an answer, no crash.
        let whole = file(&[&[0, 0x90, 60, 127, 96, 60, 0]]);
        for end in 0..whole.len() {
            let _ = tracks(&whole[..end]);
        }
    }
}
