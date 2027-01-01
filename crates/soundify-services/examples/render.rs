//! Renders the self-test phrase without window or sound device, and measures the speed:
//! `cargo run --release -p soundify-services --example render -- out.wav`

use std::sync::Arc;
use std::time::Instant;

use soundify_dsp::{
    built_in_room, factory_library, Engine, FilterSettings, ModSource, Multisample,
    OscillatorSettings, OwnSounds, Patch, Recording, Room, Sample, SideChain, WarpMode, Zone,
    EFFECT_NAMES, MAX_UNISON, MAX_VOICES, OSCILLATOR_KINDS, SELF_TEST_SECONDS,
};
use soundify_model::{patch, Instrument, OscParam, Oscillator, ParamId, SharedState};

const RATE: u32 = 48_000;
const UNISON_A: ParamId = ParamId::osc(Oscillator::A, OscParam::Unison);
const UNISON_B: ParamId = ParamId::osc(Oscillator::B, OscParam::Unison);

fn main() -> anyhow::Result<()> {
    let path = std::env::args().nth(1).unwrap_or("self-test.wav".into());
    let seconds = SELF_TEST_SECONDS;
    let samples = (seconds * RATE as f32) as usize;
    let (mut left, mut right) = (vec![0.0; samples], vec![0.0; samples]);
    let mut patch = patch(|id| id.spec().default);

    let mut engine = Engine::new(factory_library(), RATE as f32, patch);
    engine.start_self_test();
    engine.process(&mut left, &mut right);
    let samples = left.iter().zip(&right).flat_map(|(l, r)| [*l, *r]);
    soundify_files::write(path.as_ref(), RATE, 2, samples)?;
    println!("wrote {path}");

    let plain = patch;
    // The heaviest load the synth allows: every voice with full unison on both oscillators.
    for oscillator in &mut patch.oscillators[..2] {
        oscillator.enabled = true;
        oscillator.unison = MAX_UNISON;
    }
    patch.sub.enabled = true;
    patch.noise.enabled = true;
    // The longest built-in room.
    let room = Room::new(&built_in_room(4, RATE as f32), RATE as f32, RATE as f32);
    let room = Some(Arc::new(room));
    let one_note = |name: &str, patch: Patch| {
        let mut engine = Engine::new(factory_library(), RATE as f32, patch);
        engine.set_room(&room);
        engine.note_on(60, 1.0);
        let (mut l, mut r) = ([0.0; 128], [0.0; 128]);
        let (mut all, mut longest) = (0.0, 0.0_f32);
        const BLOCKS: usize = 2_000;
        for _ in 0..BLOCKS {
            let start = Instant::now();
            engine.process(&mut l, &mut r);
            let time = start.elapsed().as_secs_f32();
            all += time;
            longest = longest.max(time);
        }
        let share = 100.0 * RATE as f32 / 128.0;
        let (mean, longest) = (all / BLOCKS as f32 * share, longest * share);
        println!("one note, {name}: {mean:.1} %, slowest 128 samples {longest:.0} %");
    };
    let mut measure = |name: &str, patch: Patch| {
        let mut engine = Engine::new(factory_library(), RATE as f32, patch);
        engine.set_room(&room);
        for i in 0..MAX_VOICES {
            engine.note_on(36 + 3 * i as u8, 1.0);
        }
        // Other programs disturb some of the parts, so the fastest one counts.
        let part = RATE as usize / 5;
        let parts = left.chunks_mut(part).zip(right.chunks_mut(part)).take(8);
        let times = parts.map(|(l, r)| {
            let start = Instant::now();
            engine.process(l, r);
            start.elapsed().as_secs_f32()
        });
        let load = times.fold(f32::MAX, f32::min) * 5.0 * 100.0;
        println!("{name}: {load:.0} % of one core");
    };
    patch.filters[0].drive = 0.5;
    let two = patch;
    println!("{MAX_VOICES} voices");
    measure("start sound", plain);
    println!("{MAX_VOICES} voices, 2 oscillators x {MAX_UNISON} unison, sub and noise");
    measure("no warp", patch);
    patch.filters[0].enabled = true;
    measure("no warp, filter", patch);
    patch.oscillators[0].warp = WarpMode::Fm;
    patch.oscillators[0].warp_amount = 0.5;
    measure("A with FM, filter", patch);
    patch.oscillators[1].warp = WarpMode::Fm;
    patch.oscillators[1].warp_amount = 0.5;
    measure("both with FM, filter", patch);
    for oscillator in &mut patch.oscillators {
        oscillator.unison = 5;
    }
    measure("both with FM, filter, 5 unison", patch);

    let mut three = two;
    three.oscillators[2] = OscillatorSettings {
        enabled: true,
        ..two.oscillators[1]
    };
    three.filters = [true, true].map(|enabled| FilterSettings {
        enabled,
        drive: 0.5,
        ..Default::default()
    });
    measure("3 oscillators, 2 filters", three);

    for oscillator in &mut three.oscillators {
        oscillator.warp = WarpMode::Fm;
        oscillator.warp_amount = 0.5;
    }
    measure("all three with FM, 2 filters", three);
    three.oscillators = three
        .oscillators
        .map(|o| OscillatorSettings { unison: 5, ..o });
    measure("the same, 5 unison", three);
    three.filters = three.filters.map(|f| FilterSettings { kind: 13, ..f });
    measure("the same with vowel filters", three);
    three.filters = three.filters.map(|f| FilterSettings { kind: 24, ..f });
    measure("the same with dirty ladders", three);
    three.filters = three.filters.map(|f| FilterSettings { kind: 26, ..f });
    measure("the same with ring modulators", three);

    // Recordings; the engine is the same, only the sound differs.
    let recording: Vec<[f32; 2]> = (0..10 * RATE)
        .map(|i| {
            // With noise, so that it has as many tones as an oscillator can play.
            let noise = (i as f32 * 12.9898).sin() * 43_758.547;
            let noise = 0.3 * (noise - noise.floor() - 0.5);
            [
                (i as f32 * 0.05).sin() + noise,
                (i as f32 * 0.051).sin() + noise,
            ]
        })
        .collect();
    // Two layers in stereo that sound together, with zones of three keys, as in a good piano.
    let zones = (0..42_u8).flat_map(|i| {
        [0, 1].map(|recording| Zone {
            recording,
            keys: 3 * i..=3 * i + 2,
            root: f32::from(3 * i + 1),
            ..Zone::default()
        })
    });
    let tone = Recording::new(&recording, RATE as f32, None, 40.0);
    let instrument = Arc::new(Multisample::new(vec![tone.clone(), tone], zones.collect()));
    let start = Instant::now();
    let recording = Arc::new(Sample::new(&recording, RATE as f32));
    let seconds_needed = start.elapsed().as_secs_f32();
    println!("a recording of 10 s is ready after {seconds_needed:.2} s");
    for (kind, name) in OSCILLATOR_KINDS.iter().enumerate().skip(1) {
        for unison in [1, 5, 16] {
            let mut p = patch;
            for o in &mut p.oscillators {
                (o.kind, o.unison) = (kind, unison);
                (o.sample.loop_mode, o.sample.grain_rate) = (1, 200.0);
            }
            let mut engine = Engine::new(factory_library(), RATE as f32, p);
            engine.set_own_sounds(OwnSounds {
                samples: Some(&std::array::from_fn(|_| Some(recording.clone()))),
                instruments: Some(&std::array::from_fn(|_| Some(instrument.clone()))),
                ..OwnSounds::default()
            });
            for i in 0..MAX_VOICES {
                engine.note_on(36 + 3 * i as u8, 1.0);
            }
            let (mut l, mut r) = ([0.0; 256], [0.0; 256]);
            let start = Instant::now();
            for _ in 0..400 {
                engine.process(&mut l, &mut r);
            }
            let load = start.elapsed().as_secs_f32() / (102_400.0 / RATE as f32) * 100.0;
            println!("2 x {name}, {unison} unison: {load:.0} % of one core");
        }
    }

    let effects = patch.effects.enabled;
    patch.effects.enabled = effects.map(|_| true);
    patch.effects.compressor.multiband = true;
    measure("the same with all effects", patch);
    patch.side_chains = std::array::from_fn(|_| SideChain {
        effects: patch.effects,
        ..Default::default()
    });
    patch.split.mode = 2;
    measure("the same with all effects in all three chains", patch);
    patch.split.mode = 0;
    patch.effects.enabled = effects;
    // Every effect alone behind a single simple note.
    for (which, name) in EFFECT_NAMES.iter().enumerate() {
        let mut p = plain;
        p.effects.enabled = std::array::from_fn(|e| e == which);
        one_note(name, p);
    }

    // The same with every assignment in use, all moving.
    let mut modulated = |assigned: bool| {
        let shared = Arc::new(SharedState::default());
        if assigned {
            let targets = ParamId::all().filter(|t| t.part().is_some());
            for (target, source) in targets.zip(ModSource::all().cycle()) {
                shared.matrix().assign(source, target);
            }
        }
        let mut instrument = Instrument::new(RATE as f32, shared);
        for i in 0..MAX_VOICES {
            instrument.note_on(36 + 3 * i as u8, 1.0);
        }
        let full = |id: ParamId| match id {
            UNISON_A | UNISON_B => 1.0,
            // It would play one note instead of all.
            _ if id == ParamId::arpeggiator().enabled => 0.0,
            _ if id.spec().key.ends_with("_enabled") => 1.0,
            _ => id.spec().default,
        };
        let start = Instant::now();
        for (l, r) in left.chunks_mut(256).zip(right.chunks_mut(256)) {
            instrument.begin_block(full, None, true);
            instrument.process(l, r);
        }
        start.elapsed().as_secs_f32() / seconds * 100.0
    };
    println!(
        "everything on, 16 unison: {:.0} %, with 32 assignments {:.0} %",
        modulated(false),
        modulated(true)
    );

    // The cost of a moving warp knob: a new cycle every few milliseconds.
    patch.oscillators[1].warp = WarpMode::Sync;
    patch.oscillators[0].warp = WarpMode::Sync;
    let moving = |moves: bool| {
        let mut engine = Engine::new(factory_library(), RATE as f32, patch);
        engine.note_on(60, 1.0);
        let mut patch = patch;
        let start = Instant::now();
        for i in 0..1_000 {
            if moves {
                patch.oscillators[0].warp_amount = i as f32 / 1_000.0;
                patch.oscillators[1].warp_amount = i as f32 / 1_000.0;
            }
            engine.set_patch(patch);
            engine.process(&mut [0.0; 256], &mut [0.0; 256]);
        }
        start.elapsed().as_secs_f32() / (256_000.0 / RATE as f32) * 100.0
    };
    println!(
        "both warp knobs moving: {:.1} % more",
        moving(true) - moving(false)
    );
    Ok(())
}
