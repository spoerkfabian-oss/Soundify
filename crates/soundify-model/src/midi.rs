//! What the app's MIDI keyboards play, as a state that the audio thread reads: no note can
//! hang because a message got lost.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

use crate::shared::{AtomicKeys, Keys};

const NOTES: usize = 128;

/// Keys, pitch wheel and sustain pedal of all connected MIDI keyboards together.
#[derive(Debug)]
pub struct MidiState {
    held: AtomicKeys,
    /// Keys pressed since the audio thread last looked.
    tapped: AtomicKeys,
    /// Of the last press, 1 to 127.
    velocities: [AtomicU8; NOTES],
    /// -1 to 1 (`f32` bits).
    bend: AtomicU32,
    pedal: AtomicBool,
}

impl Default for MidiState {
    fn default() -> Self {
        Self {
            held: AtomicKeys::default(),
            tapped: AtomicKeys::default(),
            velocities: [const { AtomicU8::new(0) }; NOTES],
            bend: AtomicU32::new(0),
            pedal: AtomicBool::new(false),
        }
    }
}

impl MidiState {
    /// Takes in one message from a keyboard, on any channel. Unknown and incomplete ones are
    /// ignored.
    pub fn receive(&self, message: &[u8]) {
        let &[status, first, ref rest @ ..] = message else {
            return;
        };
        // Data bytes are below 128; anything else is damaged.
        let second = rest.first().copied().unwrap_or(0);
        if first > 127 || second > 127 {
            return;
        }
        let key: Keys = 1 << first;
        match (status & 0xF0, first) {
            (0x90, _) if second > 0 => {
                self.velocities[usize::from(first)].store(second, Ordering::Release);
                self.tapped.add(key);
                self.held.add(key);
            }
            (0x80 | 0x90, _) => self.held.remove(key),
            (0xB0, 64) => self.pedal.store(second >= 64, Ordering::Release),
            // All sound off, all notes off.
            (0xB0, 120 | 123) => self.release_all(),
            (0xE0, _) => {
                let position = f32::from(second) * 128.0 + f32::from(first);
                let bend = ((position - 8192.0) / 8191.0).max(-1.0);
                self.bend.store(bend.to_bits(), Ordering::Release);
            }
            _ => {}
        }
    }

    /// No key and no pedal is down any more and the wheel is in the centre, for example
    /// because a keyboard was unplugged.
    pub fn release_all(&self) {
        self.tapped.take();
        self.held.store(0);
        self.pedal.store(false, Ordering::Release);
        self.bend.store(0, Ordering::Release);
    }

    /// Audio thread: keys that are down, and keys pressed since the last call.
    pub(crate) fn take_keys(&self) -> (Keys, Keys) {
        // `held` first: a key pressed between the two is then found as tapped and starts once.
        let held = self.held.load();
        (held, self.tapped.take())
    }

    /// Audio thread: velocity of the last press of a note, 0 to 1.
    pub(crate) fn velocity(&self, note: u8) -> f32 {
        let velocity = self.velocities.get(usize::from(note));
        velocity.map_or(0.0, |v| f32::from(v.load(Ordering::Acquire)) / 127.0)
    }

    /// Audio thread: pitch wheel (-1 to 1) and sustain pedal.
    pub(crate) fn controls(&self) -> (f32, bool) {
        let bend = f32::from_bits(self.bend.load(Ordering::Acquire));
        (bend, self.pedal.load(Ordering::Acquire))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_arrive_on_every_channel() {
        let m = MidiState::default();
        m.receive(&[0x95, 60, 127]);
        m.receive(&[0x90, 127, 1]);
        assert_eq!(m.take_keys(), (1 << 60 | 1 << 127, 1 << 60 | 1 << 127));
        assert_eq!(m.velocity(60), 1.0);
        m.receive(&[0x85, 60, 64]);
        // Many keyboards send a press without velocity instead of a release.
        m.receive(&[0x90, 127, 0]);
        assert_eq!(m.take_keys(), (0, 0));
    }

    #[test]
    fn the_wheel_reaches_both_ends_and_the_exact_centre() {
        let m = MidiState::default();
        for (message, bend) in [([0, 0], -1.0), ([0, 64], 0.0), ([127, 127], 1.0)] {
            m.receive(&[0xE0, message[0], message[1]]);
            assert_eq!(m.controls().0, bend);
        }
    }

    #[test]
    fn all_notes_off_also_lifts_the_pedal() {
        let m = MidiState::default();
        m.receive(&[0x90, 60, 100]);
        m.receive(&[0xB0, 64, 127]);
        assert!(m.controls().1);
        m.receive(&[0xB0, 123, 0]);
        assert_eq!((m.take_keys(), m.controls()), ((0, 0), (0.0, false)));
    }

    #[test]
    fn damaged_messages_are_ignored() {
        let m = MidiState::default();
        for message in [
            &[][..],
            &[0x90],
            &[0x90, 60],
            &[0x90, 200, 100],
            &[0x90, 60, 200],
            &[0xF8],
            &[0xF0, 1, 2, 3],
        ] {
            m.receive(message);
        }
        assert_eq!(m.take_keys(), (0, 0));
    }
}
