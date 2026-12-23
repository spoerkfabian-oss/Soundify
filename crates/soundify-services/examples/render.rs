//! Renders the self-test phrase without window or sound device, and measures the speed:
//! `cargo run --release -p soundify-services --example render -- out.wav`

use std::time::Instant;

use soundify_dsp::{
    factory_library, Engine, Patch, WarpMode, MAX_UNISON, MAX_VOICES, SELF_TEST_SECONDS,
};
use soundify_model::patch;

const RATE: u32 = 48_000;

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

    // The heaviest load the synth allows: every voice with full unison on both oscillators.
    for oscillator in &mut patch.oscillators {
        oscillator.enabled = true;
        oscillator.unison = MAX_UNISON;
    }
    patch.sub.enabled = true;
    patch.noise.enabled = true;
    let mut measure = |name: &str, patch: Patch| {
        let mut engine = Engine::new(factory_library(), RATE as f32, patch);
        for i in 0..MAX_VOICES {
            engine.note_on(36 + 3 * i as u8, 1.0);
        }
        let start = Instant::now();
        engine.process(&mut left, &mut right);
        let load = start.elapsed().as_secs_f32() / seconds * 100.0;
        println!("{name}: {load:.0} % of one core");
    };
    patch.filter.drive = 0.5;
    println!("{MAX_VOICES} voices, 2 oscillators x {MAX_UNISON} unison, sub and noise");
    measure("no warp", patch);
    patch.filter.enabled = true;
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
