//! Plays every sound that comes with Soundify: each must be heard, about as loud as the
//! others, and must not clip. After changing one, measure again:
//! `SOUNDIFY_BLESS=1 cargo test -p soundify-files --test factory_presets`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use soundify_model::{
    factory_presets, FactoryPreset, Instrument, ParamAccess, ParamId, ParamStore, SharedState,
};

const RATE: f32 = 48_000.0;
const VOLUMES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../soundify-model/presets/loudness.txt"
);
/// Loudness that all sounds should have, and the highest peak, in dB.
const LOUDNESS: f32 = -17.0;
const PEAK: f32 = -1.0;

struct Heard {
    loudness: f32,
    peak: f32,
}

fn decibels(x: f32) -> f32 {
    20.0 * x.max(1.0e-9).log10()
}

/// Keys that suit the sound and how long they are held.
fn phrase(sound: &FactoryPreset) -> (&'static [u8], f32) {
    match sound.category {
        "Bass" => (&[48], 2.0),
        "FX" => (&[60], 6.0),
        "Pad" => (&[60, 64, 67], 5.0),
        "Start" | "Lead" | "Sequence" | "Drums" => (&[60], 2.0),
        _ => (&[60, 64, 67], 2.0),
    }
}

/// Parts above some 100 Hz count more, as for the ear.
fn loudness(left: &[f32], right: &[f32]) -> f32 {
    let (mut low, mut high) = ([0.0_f32; 2], [0.0_f32; 2]);
    let mut power = Vec::with_capacity(left.len());
    for sample in left.iter().zip(right) {
        let mut sum = 0.0;
        for (side, x) in [*sample.0, *sample.1].into_iter().enumerate() {
            low[side] += 0.010 * (x - low[side]);
            let above = x - 0.8 * low[side];
            high[side] += 0.18 * (above - high[side]);
            let y = above + 0.6 * (above - high[side]);
            sum += y * y;
        }
        power.push(sum / 2.0);
    }
    let window = (0.4 * RATE) as usize;
    let windows = power.chunks_exact(window);
    let loudest = windows.map(|w| w.iter().sum::<f32>() / window as f32);
    10.0 * loudest.fold(1.0e-18, f32::max).log10()
}

/// `plain`: without the volume that was measured before.
fn play(sound: &FactoryPreset, plain: bool) -> Heard {
    let params = ParamStore::default();
    let shared = Arc::new(SharedState::default());
    shared
        .instruments()
        .set_loader(soundify_files::load_instrument);
    let mut instrument = Instrument::new(RATE, shared.clone());
    assert!(sound.preset().apply(&params, &shared).is_empty());
    shared.instruments().wait();
    if plain {
        let gain = ParamId::all().find(|id| id.spec().key == "fx_utility_gain");
        for id in [ParamId::MASTER, gain.unwrap()] {
            params.change(id, id.spec().default);
        }
    }
    let (keys, seconds) = phrase(sound);
    let blocks = (seconds * RATE) as usize / 256;
    let (mut left, mut right) = (Vec::new(), Vec::new());
    // Before the notes: own rooms fade in. After them: echoes.
    for block in 0..blocks + 150 + 100 {
        instrument.begin_block(|id| params.get(id), None, true);
        for key in keys {
            match block.checked_sub(100) {
                Some(0) => instrument.note_on(*key, 0.9),
                Some(at) if at == blocks => instrument.note_off(*key),
                _ => {}
            }
        }
        let (mut l, mut r) = ([0.0; 256], [0.0; 256]);
        instrument.process(&mut l, &mut r);
        left.extend(l);
        right.extend(r);
    }
    let all = left.iter().chain(&right);
    assert!(all.clone().all(|x| x.is_finite()), "{}", sound.name);
    Heard {
        loudness: loudness(&left, &right),
        peak: decibels(all.fold(0.0, |p, x| p.max(x.abs()))),
    }
}

/// Plays all of them on all cores, in the order of the list.
fn play_all(plain: bool) -> Vec<(&'static FactoryPreset, Heard)> {
    let sounds = factory_presets();
    let (next, heard) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(2, usize::from) {
            scope.spawn(|| {
                while let Some(sound) = sounds.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let result = play(sound, plain);
                    heard.lock().unwrap().push((sound, result));
                }
            });
        }
    });
    let mut all = heard.into_inner().unwrap();
    all.sort_by_key(|(sound, _)| sounds.iter().position(|s| s == *sound));
    all
}

#[test]
fn every_sound_is_heard_and_none_clips() {
    if std::env::var_os("SOUNDIFY_BLESS").is_some() {
        let mut text = String::new();
        // The first one is the start sound, which stays.
        for (sound, heard) in play_all(true).into_iter().skip(1) {
            let volume = (LOUDNESS - heard.loudness).min(PEAK - 0.5 - heard.peak);
            println!(
                "{:24} {:6.1} {:6.1} -> {volume:.1}",
                sound.name, heard.loudness, heard.peak
            );
            text += &format!("{}|{:.1} dB\n", sound.name, volume.clamp(-40.0, 24.0));
        }
        std::fs::write(VOLUMES, text).unwrap();
        return;
    }
    let mut wrong = Vec::new();
    for (sound, heard) in play_all(false).into_iter().skip(1) {
        let Heard { loudness, peak } = heard;
        // Short and sharp sounds have to be softer, or they would clip.
        let fits = (loudness - LOUDNESS).abs() < 1.5 || peak > PEAK - 2.0;
        let audible = loudness > -32.0;
        if !fits || !audible || peak > 0.0 {
            wrong.push(format!(
                "{}: {loudness:.1} dB, peak {peak:.1} dB",
                sound.name
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
