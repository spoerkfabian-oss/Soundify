//! Patterns to begin with, and patterns from MIDI files.

use soundify_dsp::{Clip, ClipNote, MAX_CLIP_BEATS};
use soundify_files::MidiNote;

/// Quarter notes of a bar.
pub const BAR: usize = 4;

/// Notes as (sixteenth, length in sixteenths, semitones above the key, velocity).
type Steps = &'static [(u8, u8, i8, f32)];

/// Names, lengths in bars and notes. The pitches stand around C4, which is where a pattern
/// sounds as written: a key then plays it in its own pitch.
pub const IDEAS: [(&str, usize, Steps); 8] = [
    (
        "Octave bass",
        1,
        &[
            (0, 2, 0, 1.0),
            (2, 2, 12, 0.7),
            (4, 2, 0, 0.9),
            (6, 2, 12, 0.7),
            (8, 2, 0, 1.0),
            (10, 2, 12, 0.7),
            (12, 2, 0, 0.9),
            (14, 1, 12, 0.7),
            (15, 1, 10, 0.6),
        ],
    ),
    (
        "Off-beat bass",
        1,
        &[
            (2, 2, 0, 1.0),
            (6, 2, 0, 1.0),
            (10, 2, 0, 1.0),
            (14, 2, 0, 1.0),
        ],
    ),
    (
        "Acid line",
        1,
        &[
            (0, 1, 0, 1.0),
            (2, 1, 0, 0.6),
            (3, 2, 12, 0.9),
            (5, 1, 3, 0.6),
            (7, 1, 0, 0.8),
            (8, 1, 0, 1.0),
            (10, 2, 10, 0.7),
            (12, 1, 0, 0.6),
            (13, 1, 15, 1.0),
            (15, 1, 5, 0.7),
        ],
    ),
    (
        "Minor arpeggio",
        1,
        &[
            (0, 1, 0, 1.0),
            (1, 1, 3, 0.6),
            (2, 1, 7, 0.7),
            (3, 1, 12, 0.8),
            (4, 1, 15, 0.9),
            (5, 1, 12, 0.6),
            (6, 1, 7, 0.7),
            (7, 1, 3, 0.6),
            (8, 1, 0, 1.0),
            (9, 1, 3, 0.6),
            (10, 1, 7, 0.7),
            (11, 1, 12, 0.8),
            (12, 1, 19, 0.9),
            (13, 1, 15, 0.6),
            (14, 1, 12, 0.7),
            (15, 1, 7, 0.6),
        ],
    ),
    (
        "House chords",
        1,
        &[
            (0, 2, 0, 0.9),
            (0, 2, 3, 0.8),
            (0, 2, 7, 0.8),
            (0, 2, 10, 0.8),
            (3, 2, 0, 0.7),
            (3, 2, 3, 0.7),
            (3, 2, 7, 0.7),
            (3, 2, 10, 0.7),
            (6, 3, -2, 0.9),
            (6, 3, 2, 0.8),
            (6, 3, 5, 0.8),
            (6, 3, 9, 0.8),
            (11, 2, -2, 0.7),
            (11, 2, 2, 0.7),
            (11, 2, 5, 0.7),
            (11, 2, 9, 0.7),
        ],
    ),
    (
        "Slow chords",
        4,
        &[
            (0, 16, 0, 0.8),
            (0, 16, 3, 0.8),
            (0, 16, 7, 0.8),
            (16, 16, -4, 0.8),
            (16, 16, 0, 0.8),
            (16, 16, 3, 0.8),
            (32, 16, 3, 0.8),
            (32, 16, 7, 0.8),
            (32, 16, 10, 0.8),
            (48, 16, -2, 0.8),
            (48, 16, 2, 0.8),
            (48, 16, 5, 0.8),
        ],
    ),
    (
        "Melody",
        2,
        &[
            (0, 3, 12, 0.9),
            (3, 3, 10, 0.8),
            (6, 2, 7, 0.8),
            (8, 6, 3, 0.9),
            (14, 2, 5, 0.7),
            (16, 3, 7, 0.9),
            (19, 3, 5, 0.8),
            (22, 2, 3, 0.7),
            (24, 8, 0, 0.9),
        ],
    ),
    (
        "Trance gate",
        1,
        &[
            (0, 1, 0, 1.0),
            (0, 1, 7, 1.0),
            (0, 1, 12, 1.0),
            (2, 1, 0, 0.8),
            (2, 1, 7, 0.8),
            (2, 1, 12, 0.8),
            (3, 1, 0, 0.6),
            (3, 1, 7, 0.6),
            (3, 1, 12, 0.6),
            (5, 1, 0, 0.9),
            (5, 1, 7, 0.9),
            (5, 1, 12, 0.9),
            (7, 2, 0, 0.8),
            (7, 2, 7, 0.8),
            (7, 2, 15, 0.8),
            (10, 1, 0, 1.0),
            (10, 1, 7, 1.0),
            (10, 1, 12, 1.0),
            (12, 1, 0, 0.7),
            (12, 1, 7, 0.7),
            (12, 1, 12, 0.7),
            (14, 1, 0, 0.9),
            (14, 1, 7, 0.9),
            (14, 1, 10, 0.9),
        ],
    ),
];

/// One of [`IDEAS`] as a pattern.
pub fn idea(bars: usize, steps: Steps) -> Clip {
    let note = |&(start, length, semitones, velocity): &(u8, u8, i8, f32)| ClipNote {
        start: f32::from(start) / 4.0,
        // A little shorter, so that repeated notes are heard as two.
        length: f32::from(length) / 4.0 * 0.9,
        note: 60_u8.saturating_add_signed(semitones),
        velocity,
        chance: 1.0,
    };
    Clip::new(steps.iter().map(note).collect(), bars * BAR)
}

/// Notes of a MIDI file as a pattern. Empty bars at the start are left out; false if the end
/// or some notes had no room.
pub fn from_midi(notes: &[MidiNote]) -> (Clip, bool) {
    let bar = BAR as f64;
    let first = notes.iter().map(|n| n.start).fold(f64::INFINITY, f64::min);
    let skipped = if first.is_finite() {
        (first / bar).floor() * bar
    } else {
        0.0
    };
    // A note that ends a hair behind the bar needs no new one.
    let end = |n: &MidiNote| n.start + n.length - skipped - 0.02;
    let end = notes.iter().map(end).fold(0.0, f64::max);
    let beats = (end / bar).ceil().max(1.0) * bar;
    let clip = Clip::new(
        notes
            .iter()
            .map(|n| ClipNote {
                start: (n.start - skipped) as f32,
                length: n.length as f32,
                note: n.note,
                velocity: n.velocity,
                chance: 1.0,
            })
            .collect(),
        (beats as usize).min(MAX_CLIP_BEATS),
    );
    let whole = clip.notes().len() == notes.len();
    (clip, whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_ideas_are_whole() {
        for (name, bars, steps) in IDEAS {
            let clip = idea(bars, steps);
            assert_eq!(clip.notes().len(), steps.len(), "{name}");
            assert_eq!(clip.beats(), bars * BAR);
        }
    }

    #[test]
    fn a_midi_file_begins_with_its_first_bar() {
        let note = |start, length| MidiNote {
            start,
            length,
            note: 60,
            velocity: 1.0,
        };
        let (clip, whole) = from_midi(&[note(9.0, 1.0), note(15.0, 1.001)]);
        assert!(whole);
        assert_eq!((clip.beats(), clip.notes()[0].start), (8, 1.0));
        let (clip, whole) = from_midi(&[note(0.0, 1.0), note(100.0, 1.0)]);
        assert_eq!((clip.beats(), clip.notes().len(), whole), (64, 1, false));
        assert_eq!(from_midi(&[]).0.beats(), 4);
    }
}
