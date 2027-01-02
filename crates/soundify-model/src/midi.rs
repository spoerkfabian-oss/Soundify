//! MIDI messages, and the way from MIDI keyboards to the audio thread.
//!
//! What the keyboards do is passed on as a state ("this key is down and was pressed 17
//! times"), not as events: nothing can overflow, and no note can hang because a message got
//! lost.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use soundify_dsp::Engine;

use crate::params::ParamId;
use crate::shared::{Keys, SharedState};

const NOTES: usize = 128;

/// What a MIDI message asks for. The channel does not matter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MidiMessage {
    /// A key went down.
    NoteOn {
        /// 0 to 127.
        note: u8,
        /// 1 to 127.
        velocity: u8,
    },
    /// A key came up.
    NoteOff {
        /// 0 to 127.
        note: u8,
    },
    /// -1 (down) to 1 (up).
    PitchBend(f32),
    /// 0 to 1.
    ModWheel(f32),
    /// Aftertouch of the whole keyboard, 0 to 1.
    Pressure(f32),
    /// The sustain pedal is down.
    Sustain(bool),
    /// Everything must become silent.
    AllNotesOff,
    /// Pitch bend, mod wheel, aftertouch and pedal go to their rest positions.
    ResetControllers,
}

impl MidiMessage {
    /// Reads one message as a device sends it. Broken ones and those that mean nothing to
    /// Soundify give `None`.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if let [0xD0..=0xDF, pressure @ 0..=127, ..] = bytes {
            return Some(Self::Pressure(f32::from(*pressure) / 127.0));
        }
        let &[status, first, second] = bytes.first_chunk::<3>()?;
        if first > 127 || second > 127 {
            return None;
        }
        match status & 0xF0 {
            0x80 => Some(Self::NoteOff { note: first }),
            // The usual way to say that a key came up.
            0x90 if second == 0 => Some(Self::NoteOff { note: first }),
            0x90 => Some(Self::NoteOn {
                note: first,
                velocity: second,
            }),
            0xB0 => Self::from_controller(first, f32::from(second) / 127.0),
            0xE0 => {
                let value = f32::from(u16::from(second) << 7 | u16::from(first)) - 8192.0;
                Some(Self::PitchBend((value / 8191.0).max(-1.0)))
            }
            _ => None,
        }
    }

    /// What controller number `cc` with a value from 0 to 1 means, if anything.
    pub fn from_controller(cc: u8, value: f32) -> Option<Self> {
        /// The pedal counts as down from here on: 64 of 127, so just above the middle, which
        /// some DAWs send for "never touched".
        const PEDAL_DOWN: f32 = 63.9 / 127.0;
        if !value.is_finite() {
            return None;
        }
        match cc {
            1 => Some(Self::ModWheel(value)),
            64 => Some(Self::Sustain(value >= PEDAL_DOWN)),
            121 => Some(Self::ResetControllers),
            // All sound off, all notes off, and four that include it.
            120 | 123..=127 => Some(Self::AllNotesOff),
            _ => None,
        }
    }
}

/// What all MIDI keyboards together do at the moment.
#[derive(Debug)]
pub(crate) struct MidiState {
    /// Per note: how often it was pressed (16 bits), how many keyboards hold it (8 bits) and
    /// the last velocity (8 bits).
    notes: [AtomicU32; NOTES],
    /// How often the last pedal came up (16 bits) and how many are down (16 bits).
    pedal: AtomicU32,
    /// `f32` bits.
    bend: AtomicU32,
    /// `f32` bits.
    wheel: AtomicU32,
    /// `f32` bits.
    pressure: AtomicU32,
}

impl Default for MidiState {
    fn default() -> Self {
        Self {
            notes: std::array::from_fn(|_| AtomicU32::new(0)),
            pedal: AtomicU32::new(0),
            bend: AtomicU32::new(0),
            wheel: AtomicU32::new(0),
            pressure: AtomicU32::new(0),
        }
    }
}

const ONE_PRESS: u32 = 1 << 16;
const ONE_HOLDER: u32 = 1 << 8;

fn presses(note: u32) -> u16 {
    (note >> 16) as u16
}

fn is_held(note: u32) -> bool {
    note & 0xFF00 != 0
}

fn change(atomic: &AtomicU32, change: impl Fn(u32) -> u32) {
    // `change` always gives a value, so this cannot fail.
    let _ = atomic.fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| Some(change(v)));
}

impl MidiState {
    /// Takes over the mod wheel of another one.
    pub(crate) fn copy_wheel(&self, other: &Self) {
        let wheel = other.wheel.load(Ordering::Acquire);
        self.wheel.store(wheel, Ordering::Release);
    }

    fn press(&self, note: u8, velocity: u8, new_holder: bool) {
        let Some(atomic) = self.notes.get(usize::from(note)) else {
            return;
        };
        change(atomic, |v| {
            let v = v.wrapping_add(ONE_PRESS) & !0xFF | u32::from(velocity);
            v + if new_holder { ONE_HOLDER } else { 0 }
        });
    }

    fn release(&self, note: u8) {
        if let Some(atomic) = self.notes.get(usize::from(note)) {
            change(atomic, |v| if is_held(v) { v - ONE_HOLDER } else { v });
        }
    }

    fn pedal_down(&self) {
        change(&self.pedal, |v| v + 1);
    }

    fn pedal_up(&self) {
        change(&self.pedal, |v| match v & 0xFFFF {
            0 => v,
            1 => v.wrapping_add(ONE_PRESS) & !0xFFFF,
            _ => v - 1,
        });
    }
}

/// One MIDI keyboard. When it is dropped, for example because it was unplugged, its keys and
/// its pedal come up.
#[derive(Debug)]
pub struct MidiSource {
    shared: Arc<SharedState>,
    held: Keys,
    pedal: bool,
    /// It has moved pitch bend, mod wheel or aftertouch away from rest.
    bent: bool,
    wheeled: bool,
    pressed: bool,
    /// The only channel it listened to at the last message.
    channel: Option<u8>,
}

impl MidiSource {
    /// A keyboard without a key down.
    pub fn new(shared: Arc<SharedState>) -> Self {
        Self {
            channel: shared.rules().channel(),
            shared,
            held: 0,
            pedal: false,
            bent: false,
            wheeled: false,
            pressed: false,
        }
    }

    /// Takes in one message as the device sent it. Returns the new position of a knob that is
    /// connected with the moved control.
    pub fn receive(&mut self, bytes: &[u8]) -> Option<(ParamId, f32)> {
        let control = match bytes {
            [0xB0..=0xBF, cc @ 0..=127, value @ 0..=127, ..] => Some((*cc, *value)),
            _ => None,
        };
        let message = MidiMessage::parse(bytes);
        if message.is_none() && control.is_none() {
            return None;
        }
        let channel = self.shared.rules().channel();
        if channel != self.channel {
            // What the channel of before still holds would never end.
            self.release(Keys::MAX);
            self.rest();
            self.channel = channel;
        }
        let from = bytes.first().map(|status| (status & 0x0F) + 1);
        if channel.is_some() && channel != from {
            return None;
        }
        if let Some((cc, value)) = control {
            if let Some(id) = self.shared.midi_knobs().moved(cc) {
                if cc == 1 && self.wheeled {
                    // It makes no vibrato any more.
                    self.wheel(0.0);
                }
                return Some((id, id.spec().nearest(f32::from(value) / 127.0)));
            }
        }
        let state = self.shared.midi();
        match message? {
            MidiMessage::NoteOn { note, velocity } => {
                let key = 1 << note;
                let velocity = self.shared.rules().touch().apply(velocity);
                state.press(note, velocity, self.held & key == 0);
                self.held |= key;
            }
            MidiMessage::NoteOff { note } => self.release(1 << note),
            MidiMessage::PitchBend(bend) => self.bend(bend),
            MidiMessage::ModWheel(wheel) => self.wheel(wheel),
            MidiMessage::Pressure(pressure) => self.pressure(pressure),
            MidiMessage::Sustain(down) => self.pedal(down),
            MidiMessage::AllNotesOff => {
                self.release(Keys::MAX);
                self.pedal(false);
            }
            MidiMessage::ResetControllers => self.rest(),
        }
        None
    }

    fn release(&mut self, keys: Keys) {
        let released = self.held & keys;
        (0..NOTES as u8)
            .filter(|n| released >> n & 1 == 1)
            .for_each(|n| self.shared.midi().release(n));
        self.held &= !keys;
    }

    fn pedal(&mut self, down: bool) {
        if down != self.pedal {
            self.pedal = down;
            let state = self.shared.midi();
            if down {
                state.pedal_down();
            } else {
                state.pedal_up();
            }
        }
    }

    fn bend(&mut self, bend: f32) {
        self.bent = bend != 0.0;
        let bend = bend.to_bits();
        self.shared.midi().bend.store(bend, Ordering::Release);
    }

    fn wheel(&mut self, wheel: f32) {
        self.wheeled = wheel != 0.0;
        let wheel = wheel.to_bits();
        self.shared.midi().wheel.store(wheel, Ordering::Release);
    }

    fn pressure(&mut self, pressure: f32) {
        self.pressed = pressure != 0.0;
        let pressure = pressure.to_bits();
        let state = self.shared.midi();
        state.pressure.store(pressure, Ordering::Release);
    }

    /// Lets go of everything but the keys. What another keyboard has moved stays.
    fn rest(&mut self) {
        self.pedal(false);
        if self.bent {
            self.bend(0.0);
        }
        if self.wheeled {
            self.wheel(0.0);
        }
        if self.pressed {
            self.pressure(0.0);
        }
    }
}

impl Drop for MidiSource {
    fn drop(&mut self) {
        self.release(Keys::MAX);
        self.rest();
    }
}

/// The audio thread's side: tells the engine what has changed.
#[derive(Debug)]
pub(crate) struct MidiFollower {
    /// How often every note was pressed when it was last looked at.
    presses: [u16; NOTES],
    playing: Keys,
    lifts: u16,
    pedal: bool,
    bend: u32,
    wheel: u32,
    pressure: u32,
}

impl MidiFollower {
    /// Keys that are already down stay silent; pedal, bend and wheel apply.
    pub fn new(state: &MidiState) -> Self {
        Self {
            presses: std::array::from_fn(|n| presses(state.notes[n].load(Ordering::Acquire))),
            playing: 0,
            lifts: presses(state.pedal.load(Ordering::Acquire)),
            pedal: false,
            bend: 0,
            wheel: 0,
            pressure: 0,
        }
    }

    /// Call when the engine was reset: it has forgotten notes and controllers.
    pub fn engine_was_reset(&mut self) {
        self.playing = 0;
        self.pedal = false;
        self.bend = 0;
        self.wheel = 0;
        self.pressure = 0;
    }

    /// Call before every block. Without a MIDI keyboard this does nothing, so what a DAW
    /// sends stays in force. Real-time safe.
    pub fn follow(&mut self, state: &MidiState, engine: &mut Engine) {
        let pedal = state.pedal.load(Ordering::Acquire);
        let lifted = std::mem::replace(&mut self.lifts, presses(pedal)) != self.lifts;
        if self.pedal && lifted {
            engine.set_sustain(false);
            self.pedal = false;
        }
        let mut released: Keys = 0;
        for ((note, atomic), seen) in (0..).zip(&state.notes).zip(&mut self.presses) {
            let now = atomic.load(Ordering::Acquire);
            let key = 1 << note;
            if presses(now) != *seen {
                *seen = presses(now);
                engine.note_on(note, (now & 0xFF) as f32 / 127.0);
                self.playing |= key;
                // If it is up again already, it is let go in the next block, or it would end
                // before it sounded.
            } else if self.playing & key != 0 && !is_held(now) {
                released |= key;
            }
        }
        if pedal & 0xFFFF != 0 && !self.pedal {
            engine.set_sustain(true);
            self.pedal = true;
        }
        if released != 0 {
            (0..NOTES as u8)
                .filter(|n| released >> n & 1 == 1)
                .for_each(|n| engine.note_off(n));
            self.playing &= !released;
        }
        let bend = state.bend.load(Ordering::Acquire);
        if std::mem::replace(&mut self.bend, bend) != bend {
            engine.set_pitch_bend(f32::from_bits(bend));
        }
        let wheel = state.wheel.load(Ordering::Acquire);
        if std::mem::replace(&mut self.wheel, wheel) != wheel {
            engine.set_mod_wheel(f32::from_bits(wheel));
        }
        let pressure = state.pressure.load(Ordering::Acquire);
        if std::mem::replace(&mut self.pressure, pressure) != pressure {
            engine.set_pressure(f32::from_bits(pressure));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Instrument;

    #[test]
    fn messages_are_understood() {
        use MidiMessage::*;
        let on = |note, velocity| Some(NoteOn { note, velocity });
        for (bytes, wanted) in [
            (&[0x90, 60, 100][..], on(60, 100)),
            (&[0x9F, 127, 1], on(127, 1)),
            (&[0x90, 60, 0], Some(NoteOff { note: 60 })),
            (&[0x83, 60, 64], Some(NoteOff { note: 60 })),
            (&[0xE0, 0, 0], Some(PitchBend(-1.0))),
            (&[0xE0, 0, 64], Some(PitchBend(0.0))),
            (&[0xE5, 127, 127], Some(PitchBend(1.0))),
            (&[0xB0, 1, 127], Some(ModWheel(1.0))),
            (&[0xB0, 64, 64], Some(Sustain(true))),
            (&[0xB0, 64, 63], Some(Sustain(false))),
            (&[0xB0, 123, 0], Some(AllNotesOff)),
            (&[0xB0, 121, 0], Some(ResetControllers)),
            (&[0xB0, 7, 100], None),
            (&[0xF8], None),
            (&[0xC0, 5], None),
            (&[0xD3, 127], Some(Pressure(1.0))),
            (&[0xD0, 200], None),
            (&[0xD0], None),
            (&[0x90, 60], None),
            (&[0x90, 200, 100], None),
            (&[60, 100, 1], None),
            (&[], None),
        ] {
            assert_eq!(MidiMessage::parse(bytes), wanted, "{bytes:?}");
        }
        // Between the steps of a real pedal, as a DAW may send it for "never touched".
        assert_eq!(MidiMessage::from_controller(64, 0.5), Some(Sustain(false)));
        assert_eq!(MidiMessage::from_controller(1, f32::NAN), None);
    }

    struct Setup {
        shared: Arc<SharedState>,
        instrument: Instrument,
    }

    impl Setup {
        fn new() -> Self {
            let shared = Arc::new(SharedState::default());
            let instrument = Instrument::new(48_000.0, shared.clone());
            Self { shared, instrument }
        }

        fn keyboard(&self) -> MidiSource {
            MidiSource::new(self.shared.clone())
        }

        fn blocks(&mut self, count: usize) -> u32 {
            for _ in 0..count {
                self.instrument
                    .begin_block(|id| id.spec().default, None, true);
                self.instrument.process(&mut [0.0; 256], &mut [0.0; 256]);
            }
            self.shared.voices()
        }
    }

    #[test]
    fn a_connected_control_turns_its_knob_and_nothing_else() {
        let s = Setup::new();
        let mut k = s.keyboard();
        let wheel = || f32::from_bits(s.shared.midi().wheel.load(Ordering::Acquire));
        let knobs = s.shared.midi_knobs();
        assert_eq!(k.receive(&[0xB0, 74, 127]), None);
        k.receive(&[0xB0, 1, 127]);
        assert_eq!(wheel(), 1.0);
        knobs.wait_for(Some(ParamId::FILTER_CUTOFF));
        // Keys play on meanwhile, and other channels do not count.
        s.shared.rules().set_channel(Some(1));
        assert_eq!(k.receive(&[0x90, 60, 100]), None);
        assert_eq!(k.receive(&[0xB1, 74, 1]), None);
        let moved = k.receive(&[0xB0, 1, 127]);
        assert_eq!(moved, Some((ParamId::FILTER_CUTOFF, 1.0)));
        assert_eq!(wheel(), 0.0);
        k.receive(&[0xB0, 1, 64]);
        assert_eq!(wheel(), 0.0);
        // Broken messages move nothing.
        assert_eq!(k.receive(&[0xB0, 1]), None);
        assert_eq!(k.receive(&[0xB0, 1, 200]), None);
        // A knob with steps only stands on one of them.
        let octave = ParamId::osc(crate::Oscillator::A, crate::OscParam::Octave);
        knobs.wait_for(Some(octave));
        let (_, position) = k.receive(&[0xB0, 20, 70]).unwrap();
        assert_eq!(position, octave.spec().nearest(position));
        assert_ne!(position, 70.0 / 127.0);
    }

    /// Longer than a release.
    const LONG: usize = 400;

    #[test]
    fn a_key_sounds_until_it_comes_up() {
        let mut s = Setup::new();
        let mut k = s.keyboard();
        k.receive(&[0x90, 60, 100]);
        assert_eq!(s.blocks(LONG), 1);
        k.receive(&[0x90, 60, 0]);
        assert_eq!(s.blocks(LONG), 0);
        // Down and up between two blocks.
        k.receive(&[0x90, 60, 100]);
        k.receive(&[0x80, 60, 0]);
        assert_eq!(s.blocks(1), 1);
        assert_eq!(s.blocks(LONG), 0);
    }

    #[test]
    fn a_note_held_on_two_keyboards_ends_with_the_last() {
        let mut s = Setup::new();
        let (mut a, mut b) = (s.keyboard(), s.keyboard());
        a.receive(&[0x90, 60, 100]);
        b.receive(&[0x90, 60, 100]);
        // Pressed twice without coming up in between.
        b.receive(&[0x90, 60, 90]);
        a.receive(&[0x80, 60, 0]);
        assert_eq!(s.blocks(LONG), 1);
        b.receive(&[0x80, 60, 0]);
        b.receive(&[0x80, 60, 0]);
        assert_eq!(s.blocks(LONG), 0);
    }

    #[test]
    fn unplugging_releases_keys_and_pedal() {
        let mut s = Setup::new();
        let mut k = s.keyboard();
        k.receive(&[0xB0, 64, 127]);
        k.receive(&[0x90, 60, 100]);
        k.receive(&[0x90, 64, 100]);
        k.receive(&[0x80, 64, 0]);
        k.receive(&[0xE0, 0, 0]);
        k.receive(&[0xD0, 90]);
        assert_eq!(s.blocks(LONG), 2, "one by its key, one by the pedal");
        drop(k);
        assert_eq!(s.blocks(LONG), 0);
        assert_eq!(s.shared.midi().bend.load(Ordering::Relaxed), 0);
        assert_eq!(s.shared.midi().pressure.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn one_channel_can_be_chosen_while_keys_are_down() {
        let mut s = Setup::new();
        let mut k = s.keyboard();
        k.receive(&[0x90, 60, 100]);
        k.receive(&[0xB0, 64, 127]);
        s.shared.rules().set_channel(Some(3));
        // Not for channel 3, but a sign of life: the note of before must end.
        k.receive(&[0x80, 60, 0]);
        k.receive(&[0x91, 62, 100]);
        assert_eq!(s.blocks(LONG), 0);
        k.receive(&[0x92, 62, 100]);
        k.receive(&[0x81, 62, 0]);
        assert_eq!(s.blocks(LONG), 1);
        k.receive(&[0x82, 62, 0]);
        assert_eq!(s.blocks(LONG), 0);
    }

    #[test]
    fn a_pedal_that_comes_up_only_briefly_still_ends_the_notes() {
        let mut s = Setup::new();
        let mut k = s.keyboard();
        k.receive(&[0xB0, 64, 127]);
        k.receive(&[0x90, 60, 100]);
        k.receive(&[0x80, 60, 0]);
        assert_eq!(s.blocks(LONG), 1);
        k.receive(&[0xB0, 64, 0]);
        k.receive(&[0xB0, 64, 127]);
        k.receive(&[0x90, 67, 100]);
        k.receive(&[0x80, 67, 0]);
        assert_eq!(s.blocks(LONG), 1, "only the new note");
    }

    #[test]
    fn a_new_sound_output_does_not_play_old_notes() {
        let mut s = Setup::new();
        let mut k = s.keyboard();
        k.receive(&[0x90, 60, 100]);
        k.receive(&[0x90, 62, 100]);
        k.receive(&[0x80, 62, 0]);
        k.receive(&[0xB0, 64, 127]);
        s.instrument = Instrument::new(48_000.0, s.shared.clone());
        assert_eq!(s.blocks(1), 0);
        // The pedal that is still down counts.
        k.receive(&[0x90, 64, 100]);
        k.receive(&[0x80, 64, 0]);
        assert_eq!(s.blocks(LONG), 1);
    }

    #[test]
    fn a_note_that_is_cut_off_ignores_the_pedal() {
        let mut s = Setup::new();
        s.instrument.midi(MidiMessage::Sustain(true));
        s.instrument.note_on(60, 1.0);
        s.instrument.cut_off(60);
        assert_eq!(s.blocks(LONG), 0);
    }

    #[test]
    fn a_pedal_held_on_two_keyboards_ends_with_the_last() {
        let mut s = Setup::new();
        let (mut a, mut b) = (s.keyboard(), s.keyboard());
        a.receive(&[0xB0, 64, 127]);
        b.receive(&[0xB0, 64, 127]);
        a.receive(&[0x90, 60, 100]);
        a.receive(&[0x80, 60, 0]);
        drop(a);
        assert_eq!(s.blocks(LONG), 1);
        b.receive(&[0xB0, 64, 0]);
        assert_eq!(s.blocks(LONG), 0);
    }

    #[test]
    fn without_a_keyboard_the_daw_keeps_control() {
        let mut s = Setup::new();
        s.instrument.midi(MidiMessage::Sustain(true));
        s.instrument.note_on(60, 1.0);
        s.instrument.note_off(60);
        assert_eq!(s.blocks(LONG), 1);
        s.instrument.midi(MidiMessage::ResetControllers);
        assert_eq!(s.blocks(LONG), 0);
        s.instrument.note_on(60, 1.0);
        s.instrument.midi(MidiMessage::AllNotesOff);
        assert_eq!(s.blocks(LONG), 0);
    }
}
