//! Proves that MIDI and modulation neither allocate nor free memory on the audio thread.

use std::sync::Arc;

use assert_no_alloc::{assert_no_alloc, AllocDisabler};
use soundify_dsp::{ModSource, Transport};
use soundify_model::{Instrument, MidiMessage, MidiSource, ParamId, SharedState};

/// Ends the program at an allocation inside `assert_no_alloc`.
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn midi_and_modulation_are_free_of_allocations() {
    let shared = Arc::new(SharedState::default());
    let mut instrument = Instrument::new(48_000.0, shared.clone());
    let mut keyboard = MidiSource::new(shared.clone());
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
        let transport = (i % 5 > 0).then_some(Transport {
            tempo: 90.0 + value,
            beat: (i % 2 == 0).then_some(f64::from(i) / 100.0),
        });
        if i % 20 == 0 {
            shared.matrix().edit(Vec::clear);
            let targets = ParamId::all().filter(|t| t.part().is_some());
            let sources = ModSource::all().cycle().skip(i as usize / 20);
            for (target, source) in targets.skip(i as usize % 7).zip(sources) {
                shared.matrix().assign(source, target);
            }
        }
        assert_no_alloc(|| {
            instrument.begin_block(
                |id| if i % 9 == 0 { value } else { id.spec().default },
                transport,
                true,
            );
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
