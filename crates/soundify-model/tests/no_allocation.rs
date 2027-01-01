//! Proves that MIDI, modulation and effects neither allocate nor free memory on the audio thread.

use std::sync::Arc;

use assert_no_alloc::{assert_no_alloc, AllocDisabler};
use soundify_dsp::{Clip, ClipNote, ModSource, Transport, EFFECTS, LFO_COUNT, MAX_ROUTES};
use soundify_model::{Instrument, MidiMessage, MidiSource, ParamId, SharedState};

/// Ends the program at an allocation inside `assert_no_alloc`.
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn midi_modulation_and_effects_are_free_of_allocations() {
    let shared = Arc::new(SharedState::default());
    let mut instrument = Instrument::new(48_000.0, shared.clone());
    let mut keyboard = MidiSource::new(shared.clone());
    let (mut left, mut right) = ([0.0; 128], [0.0; 128]);
    let is_effect_switch =
        |id: ParamId| (0..EFFECTS).any(|e| ParamId::effect(0, e).next() == Some(id));
    let switches: Vec<ParamId> = ParamId::all().filter(|id| is_effect_switch(*id)).collect();
    let targets: Vec<ParamId> = ParamId::all().filter(|t| t.part().is_some()).collect();
    let kinds: Vec<ParamId> = (0..LFO_COUNT).map(|l| ParamId::lfo(l).kind).collect();
    let sequencer = ParamId::sequencer();
    let mut loudest = 0.0_f32;
    for i in 0..1_000_u32 {
        let byte = (i * 37 % 128) as u8;
        for status in [0x90, 0x80, 0xE0] {
            keyboard.receive(&[status, byte, (i % 128) as u8]);
        }
        keyboard.receive(&[0xD0, byte]);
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
            let sources = ModSource::all().cycle().skip(i as usize / 20);
            // Reaches every knob after a while; the matrix takes no more.
            let targets = targets.iter().cycle().skip(i as usize).take(MAX_ROUTES);
            for (target, source) in targets.zip(sources) {
                shared.matrix().assign(source, *target);
            }
            shared.matrix().edit(|all| {
                for (a, via) in all.iter_mut().zip(ModSource::all().cycle().skip(3)) {
                    a.via = (a.source != via).then_some(via);
                    a.curve = f32::from(byte) / 64.0 - 1.0;
                }
            });
        }
        // Every pattern changes while it plays, and every tenth has no notes.
        let notes = (0..i * 7 % 10).map(|n| ClipNote {
            start: n as f32 / 16.0,
            length: 0.1,
            note: 40 + n as u8,
            velocity: 0.5,
            chance: 0.9,
        });
        let clip = Clip::new(notes.collect(), 1);
        shared.clips().set(i as usize / 50 % 12, Arc::new(clip));
        shared.set_clip_runs(i % 40 > 5);
        assert_no_alloc(|| {
            instrument.begin_block(
                |id| match id {
                    _ if i % 9 == 0 => value,
                    _ if i % 100 > 10 && switches.contains(&id) => 1.0,
                    _ if i % 300 > 100 && id == sequencer.enabled => 1.0,
                    _ if id == sequencer.start => (i / 30 % 2) as f32,
                    _ if id == sequencer.pattern => {
                        id.spec().curve.position((i / 50 % 12 + 1) as f32)
                    }
                    _ if kinds.contains(&id) => id.spec().curve.position((i / 50 % 4) as f32),
                    _ => id.spec().default,
                },
                transport,
                true,
            );
            instrument.note_on(byte, 1.0);
            instrument.midi(MidiMessage::PitchBend(value));
            instrument.midi(MidiMessage::Pressure(value));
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
