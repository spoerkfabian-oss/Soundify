//! Proves that rendering neither allocates nor frees memory.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use soundify_dsp::*;

struct Counting;

thread_local! {
    static CALLS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: forwards everything to the system allocator and only counts the calls.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.with(|c| c.set(c.get() + 1));
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        CALLS.with(|c| c.set(c.get() + 1));
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn everything_on_the_audio_thread_is_free_of_allocations() {
    let oscillator = OscillatorSettings {
        enabled: true,
        table: 2,
        position: 0.3,
        warp: WarpMode::Off,
        warp_amount: 0.0,
        octave: 0,
        semitones: 0,
        fine_cents: 0.0,
        unison: 16,
        detune_cents: 20.0,
        blend: 0.8,
        width: 1.0,
        pan: 0.0,
        level: 0.7,
    };
    let mut patch = Patch {
        oscillators: [oscillator; 2],
        sub: SubSettings {
            enabled: true,
            shape: 0,
            octave: 0,
            level: 1.0,
        },
        noise: NoiseSettings {
            enabled: true,
            kind: 0,
            level: 1.0,
        },
        amp_envelope: EnvelopeSettings {
            attack: 0.01,
            decay: 0.1,
            sustain: 0.5,
            release: 0.1,
        },
        master_gain: 1.0,
    };
    let mut engine = Engine::new(factory_library(), 48_000.0, patch);
    let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);

    let before = CALLS.with(Cell::get);
    engine.start_self_test();
    for i in 0..400_usize {
        if i % 7 == 0 {
            engine.note_on(30 + (i % 60) as u8, 0.7);
        }
        if i % 9 == 0 {
            engine.note_off(30 + (i % 50) as u8);
        }
        patch.oscillators[0].position = i as f32 / 400.0;
        patch.oscillators[1].table = i % 4;
        patch.oscillators[1].unison = 1 + i % 16;
        patch.oscillators[0].warp = WarpMode::from_index(i / 10 % 8);
        patch.oscillators[1].warp = WarpMode::from_index(i / 25 % 8);
        patch.oscillators[0].warp_amount = i as f32 / 400.0;
        patch.oscillators[1].warp_amount = i as f32 / 400.0;
        patch.sub.shape = i % 4;
        patch.noise.kind = i % 2;
        engine.set_patch(patch);
        engine.process(&mut l, &mut r);
    }
    engine.release_all();
    engine.reset();
    assert_eq!(CALLS.with(Cell::get), before);
}
