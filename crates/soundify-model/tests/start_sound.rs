//! Compares the self-test phrase with the start sound against a saved loudness curve, so
//! that no change alters the sound by accident. After an intended change, write a new
//! reference: `SOUNDIFY_BLESS=1 cargo test -p soundify-model --test start_sound`.

use soundify_dsp::{factory_library, Engine, SELF_TEST_SECONDS};
use soundify_model::patch;

const RATE: f32 = 48_000.0;
/// Loudness is compared in windows of this length.
const WINDOW: usize = 4_800;
const REFERENCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/start_sound.txt");

fn render() -> (Vec<f32>, Vec<f32>) {
    let samples = (SELF_TEST_SECONDS * RATE) as usize;
    let (mut l, mut r) = (vec![0.0; samples], vec![0.0; samples]);
    let mut engine = Engine::new(factory_library(), RATE, patch(|id| id.spec().default));
    engine.start_self_test();
    engine.process(&mut l, &mut r);
    (l, r)
}

fn loudness(samples: &[f32]) -> Vec<f32> {
    samples
        .chunks(WINDOW)
        .map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt())
        .collect()
}

#[test]
fn the_start_sound_is_unchanged() {
    let (l, r) = render();
    let now: Vec<(f32, f32)> = loudness(&l).into_iter().zip(loudness(&r)).collect();
    if std::env::var_os("SOUNDIFY_BLESS").is_some() {
        let text: String = now
            .iter()
            .map(|(l, r)| format!("{l:.5} {r:.5}\n"))
            .collect();
        std::fs::write(REFERENCE, text).unwrap();
        return;
    }
    let text = std::fs::read_to_string(REFERENCE).unwrap();
    let saved: Vec<(f32, f32)> = text
        .lines()
        .map(|line| {
            let (l, r) = line.split_once(' ').unwrap();
            (l.parse().unwrap(), r.parse().unwrap())
        })
        .collect();
    assert_eq!(now.len(), saved.len());
    for (i, (now, saved)) in now.iter().zip(&saved).enumerate() {
        for (n, s) in [(now.0, saved.0), (now.1, saved.1)] {
            assert!(
                (n - s).abs() < 0.002,
                "window {i}: {now:?}, saved {saved:?}"
            );
        }
    }
}

#[test]
fn the_start_sound_uses_the_level_range_without_clipping() {
    let (l, r) = render();
    let peak = l.iter().chain(&r).fold(0.0_f32, |p, s| p.max(s.abs()));
    assert!((0.3..0.95).contains(&peak), "{peak}");
}
