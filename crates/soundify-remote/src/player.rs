//! Plays a phrase like a MIDI keyboard would.

use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use soundify_model::{MidiSource, SharedState};

use crate::control::Note;

/// A phrase that is playing. It stops when this is dropped.
#[derive(Debug)]
pub(crate) struct Player(#[allow(dead_code)] Sender<()>);

impl Player {
    pub(crate) fn start(shared: Arc<SharedState>, notes: &[Note]) -> std::io::Result<Self> {
        let events = events(notes);
        let (sender, stop) = channel();
        std::thread::Builder::new()
            .name("phrase".into())
            .spawn(move || {
                // Lets go of its keys when it is dropped, also in the middle.
                let mut keyboard = MidiSource::new(shared);
                let start = Instant::now();
                for (time, message) in events {
                    let wait = Duration::from_secs_f32(time).saturating_sub(start.elapsed());
                    if stop.recv_timeout(wait) != Err(RecvTimeoutError::Timeout) {
                        return;
                    }
                    keyboard.receive(&message);
                }
            })?;
        Ok(Self(sender))
    }
}

/// Shorter notes would end before they begin to sound.
const SHORTEST_NOTE: f32 = 0.01;

/// Time in seconds and MIDI message, in order. At the same time keys come up first, so that
/// a repeated note starts again.
fn events(notes: &[Note]) -> Vec<(f32, [u8; 3])> {
    let mut events: Vec<_> = notes
        .iter()
        .flat_map(|n| {
            let velocity = (n.velocity * 127.0).round().clamp(1.0, 127.0) as u8;
            [
                (n.start, [0x90, n.key, velocity]),
                (n.start + n.length.max(SHORTEST_NOTE), [0x80, n.key, 0]),
            ]
        })
        .collect();
    events.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1[0].cmp(&b.1[0])));
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_note_comes_up_before_it_goes_down_again() {
        let note = |start| Note {
            key: 60,
            start,
            length: 1.0,
            velocity: 0.5,
        };
        let kinds: Vec<u8> = events(&[note(1.0), note(0.0)])
            .iter()
            .map(|e| e.1[0])
            .collect();
        assert_eq!(kinds, [0x90, 0x80, 0x90, 0x80]);
    }

    #[test]
    fn a_note_without_length_does_not_hang() {
        let note = Note {
            key: 60,
            start: 1.0,
            length: 0.0,
            velocity: 0.5,
        };
        assert_eq!(events(&[note]).last().unwrap().1[0], 0x80);
    }
}
