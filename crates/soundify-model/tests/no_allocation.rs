//! Proves that MIDI neither allocates nor frees memory on the audio thread.

use std::sync::Arc;

use assert_no_alloc::{assert_no_alloc, AllocDisabler};
use soundify_model::{patch, Instrument, MidiMessage, MidiSource, SharedState};

/// Ends the program at an allocation inside `assert_no_alloc`.
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn midi_is_free_of_allocations() {
    let shared = Arc::new(SharedState::default());
    let mut instrument = Instrument::new(48_000.0, shared.clone());
    let mut keyboard = MidiSource::new(shared);
    let settings = patch(|id| id.spec().default);
    let (mut left, mut right) = ([0.0; 128], [0.0; 128]);
    let mut loudest = 0.0_f32;
    for i in 0..1_000_u32 {
        let byte = (i * 37 % 128) as u8;
        for status in [0x90, 0x80, 0xE0] {
            keyboard.receive(&[status, byte, (i % 128) as u8]);
        }
        for controller in [1, 64, 121, 123] {
            if i % u32::from(controller) == 0 {
                keyboard.receive(&[0xB0, controller, byte]);
            }
        }
        let value = f32::from(byte) / 127.0;
        assert_no_alloc(|| {
            instrument.begin_block(settings, true);
            instrument.note_on(byte, 1.0);
            instrument.midi(MidiMessage::PitchBend(value));
            // Seldom enough for the notes to be heard.
            for controller in [1, 64, 121, 123].into_iter().filter(|c| i % c == 0) {
                if let Some(m) = MidiMessage::from_controller(controller as u8, value) {
                    instrument.midi(m);
                }
            }
            instrument.process(&mut left, &mut right);
            instrument.cut_off(byte.wrapping_sub(37));
        });
        loudest = left.iter().fold(loudest, |p, s| p.max(s.abs()));
    }
    assert!(loudest > 0.01);
}
