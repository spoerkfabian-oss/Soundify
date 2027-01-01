//! Proves that rendering neither allocates nor frees memory.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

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
        own_table: false,
        position: 0.3,
        warp: WarpMode::Off,
        warp_amount: 0.0,
        warp_2: WarpMode::Off,
        warp_2_amount: 0.0,
        octave: 0,
        semitones: 0,
        fine_cents: 0.0,
        pitch: 0.5,
        unison: 16,
        detune_cents: 20.0,
        blend: 0.8,
        width: 1.0,
        pan: 0.0,
        level: 0.7,
        kind: 0,
        sample: SampleSettings::default(),
    };
    let mut patch = Patch {
        oscillators: [oscillator; 3],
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
        filters: Default::default(),
        filters_in_series: false,
        amp_envelope: EnvelopeSettings {
            attack: 0.01,
            decay: 0.1,
            sustain: 0.5,
            release: 0.1,
            ..Default::default()
        },
        effects: EffectSettings::default(),
        side_chains: Default::default(),
        split: SplitSettings::default(),
        outputs: [0; OUTPUTS],
        master_gain: 1.0,
        bend_range: 12.0,
        voicing: Default::default(),
    };
    let mut engine = Engine::new(factory_library(), 48_000.0, patch);
    // Held here too, so the engine never drops the last reference.
    let own = [0.2, 0.9].map(|level| {
        let cycle = cycle_of(&[(level, 0.0), (0.1, 0.0)], 2048);
        Arc::new(Wavetable::from_cycles_as_loud("", &[cycle]))
    });
    let recordings = [0.1, 0.4].map(|level| Arc::new(Sample::new(&[[level; 2]; 9_000], 44_100.0)));
    let instruments = [0.1, 0.4].map(|level| {
        let looped = (level > 0.2).then_some([8_000, 8_100]);
        let recording = Recording::new(&[[level; 2]; 9_000], 44_100.0, looped, 8.0);
        let zone = |turn| Zone {
            turns: [2, turn],
            ..Zone::default()
        };
        let zones = vec![zone(0), zone(1), Zone::default()];
        Arc::new(Multisample::new(vec![recording], zones))
    });
    let rooms = [0, 8].map(|which| {
        let answer = built_in_room(which, 48_000.0);
        Arc::new(Room::new(&answer, 48_000.0, 48_000.0))
    });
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
        patch.oscillators[0].own_table = i % 3 != 0;
        patch.oscillators[1].own_table = i % 5 != 0;
        let choose = |i: usize| (i % 3 != 2).then(|| own[i % 2].clone());
        let own_tables = [choose(i), choose(i / 2), choose(i / 3)];
        let choose = |i: usize| (i % 5 != 2).then(|| recordings[i % 2].clone());
        let samples = [choose(i / 9), choose(i / 7), choose(i / 11)];
        let choose = |i: usize| (i % 5 != 2).then(|| instruments[i % 2].clone());
        // At once: directly after another exchange the engine would refuse.
        engine.set_own_sounds(OwnSounds {
            tables: Some(&own_tables),
            samples: Some(&samples),
            instruments: Some(&[choose(i / 9), choose(i / 7), choose(i / 11)]),
        });
        patch.sub.shape = i % 4;
        patch.noise.kind = i % 2;
        patch.oscillators[2].enabled = i % 7 != 0;
        patch.oscillators[2].warp = WarpMode::from_index(i / 15 % 8);
        for (o, oscillator) in patch.oscillators.iter_mut().enumerate() {
            oscillator.warp_2 = WarpMode::from_index((i / 7 + 5 * o) % WARP_MODES.len());
            oscillator.warp_2_amount = (i % 9) as f32 / 8.0;
            oscillator.kind = (i / 14 + o) % OSCILLATOR_KINDS.len();
            oscillator.sample.loop_mode = i / 5 % LOOP_MODES.len();
            oscillator.sample.grain_rate = 10.0 * (i % 20) as f32;
        }
        patch.filters = std::array::from_fn(|f| FilterSettings {
            enabled: (i + 20 * f) % 50 < 35,
            kind: (i / 5 + f) % FILTER_TYPES.len(),
            cutoff_hz: 20.0 * (i % 60) as f32 * 5.0,
            resonance: (i % 11) as f32 / 10.0,
            drive: (i % 4) as f32 / 3.0,
            key_tracking: (i % 3) as f32 / 2.0,
            morph: (i % 7) as f32 / 6.0,
            sources: std::array::from_fn(|s| (i / 6 + f) % 6 != s),
        });
        patch.filters_in_series = i / 8 % 2 == 0;
        let effects = &mut patch.effects;
        effects.enabled = std::array::from_fn(|e| (i / 12 + e) % 4 != 0);
        effects.order = std::array::from_fn(|e| (i / 30 + 2 * e) % EFFECTS);
        effects.distortion.kind = i / 9 % DISTORTION_TYPES.len();
        effects.compressor.multiband = i / 40 % 2 == 0;
        effects.delay.mode = i / 70 % 2;
        effects.reverb.kind = i / 50 % REVERB_TYPES.len();
        effects.shifter.mode = i / 13 % SHIFTER_MODES.len();
        effects.convolver.length = (i % 40) as f32 / 40.0;
        // Quiet every now and then, or no other room would be taken.
        effects.convolver.mix = if i / 25 % 2 == 0 { 0.5 } else { 0.0 };
        engine.set_room(&(i / 60 % 3 != 2).then(|| rooms[i / 60 % 2].clone()));
        patch.outputs = std::array::from_fn(|o| (i / 17 + o) % (CHAINS + 1));
        patch.split.mode = i / 45 % SPLIT_MODES.len();
        for (c, chain) in patch.side_chains.iter_mut().enumerate() {
            chain.effects = patch.effects;
            chain.effects.enabled = std::array::from_fn(|e| (i / 16 + e + c) % 5 == 0);
            chain.into_main = i / 21 % 2 == 0;
        }
        engine.set_pitch_bend((i as f32 * 0.1).sin());
        engine.set_mod_wheel(i as f32 / 400.0);
        engine.set_sustain(i / 20 % 2 == 0);
        patch.voicing = VoicingSettings {
            mono: i / 35 % 3 == 1,
            legato: i / 11 % 2 == 0,
            glide_seconds: (i % 3) as f32 * 0.05,
            glide_always: i / 5 % 2 == 0,
        };
        engine.set_voice_limit(1 + i / 13 % 20);
        engine.set_wheel_vibrato(i / 30 % 2 == 0);
        engine.set_patch(patch);
        engine.set_arpeggiator(ArpSettings {
            enabled: i % 40 < 30,
            mode: i / 3 % ARP_MODES.len(),
            beats: 0.02 * (i % 5) as f32,
            octaves: i % 5,
            gate: (i % 7) as f32 / 6.0,
            swing: (i % 4) as f32 / 3.0,
            hold: i / 60 % 2 == 0,
            steps: i % 18,
            ..ArpSettings::default()
        });
        engine.process(&mut l, &mut r);
    }
    engine.release_all();
    engine.reset();
    assert_eq!(CALLS.with(Cell::get), before);
}
