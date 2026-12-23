//! Renders the self-test phrase without window or sound device, and measures the speed:
//! `cargo run --release -p soundify-services --example render -- out.wav`

use std::time::Instant;

use soundify_dsp::{factory_library, Engine, MAX_UNISON, MAX_VOICES, SELF_TEST_SECONDS};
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
    soundify_services::wav::write_stereo(path.as_ref(), RATE, &left, &right)?;
    println!("wrote {path}");

    // The heaviest load the synth allows: every voice with full unison on both oscillators.
    for oscillator in &mut patch.oscillators {
        oscillator.enabled = true;
        oscillator.unison = MAX_UNISON;
    }
    patch.sub.enabled = true;
    patch.noise.enabled = true;
    let mut engine = Engine::new(factory_library(), RATE as f32, patch);
    for i in 0..MAX_VOICES {
        engine.note_on(36 + 3 * i as u8, 1.0);
    }
    let start = Instant::now();
    engine.process(&mut left, &mut right);
    let load = start.elapsed().as_secs_f32() / seconds * 100.0;
    println!("{MAX_VOICES} voices x 2 oscillators x {MAX_UNISON} unison, sub and noise: {load:.0} % of one core");
    Ok(())
}
