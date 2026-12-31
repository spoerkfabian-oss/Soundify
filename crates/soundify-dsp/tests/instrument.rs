//! Instruments made of many recordings.

use std::sync::Arc;

use soundify_dsp::*;

const RATE: f32 = 48_000.0;

fn patch(change: impl Fn(&mut OscillatorSettings)) -> Patch {
    let off = OscillatorSettings {
        enabled: false,
        ..OscillatorSettings::plain(0)
    };
    let mut on = OscillatorSettings {
        kind: 4,
        ..OscillatorSettings::plain(0)
    };
    change(&mut on);
    Patch {
        oscillators: [on, off, off],
        sub: SubSettings {
            enabled: false,
            shape: 0,
            octave: 0,
            level: 1.0,
        },
        noise: NoiseSettings {
            enabled: false,
            kind: 0,
            level: 1.0,
        },
        filters: Default::default(),
        filters_in_series: false,
        amp_envelope: EnvelopeSettings {
            attack: 0.0,
            decay: 0.1,
            sustain: 1.0,
            release: 0.05,
            ..Default::default()
        },
        effects: EffectSettings::default(),
        side_chains: Default::default(),
        split: SplitSettings::default(),
        outputs: [0; OUTPUTS],
        master_gain: 1.0,
        bend_range: 2.0,
        voicing: Default::default(),
    }
}

fn sine(hertz: f32, rate: f32, seconds: f32) -> Vec<[f32; 2]> {
    let step = f64::from(hertz / rate) * std::f64::consts::TAU;
    let at = |i: usize| [0.3 * (i as f64 * step).sin() as f32; 2];
    (0..(seconds * rate) as usize).map(at).collect()
}

fn engine(m: Multisample, patch: Patch) -> Engine {
    let mut engine = Engine::new(factory_library(), RATE, patch);
    engine.set_own_sounds(OwnSounds {
        instruments: Some(&[Some(Arc::new(m)), None, None]),
        ..OwnSounds::default()
    });
    engine
}

fn render(engine: &mut Engine, seconds: f32) -> Vec<f32> {
    let mut left = vec![0.0; (seconds * RATE) as usize];
    let mut right = left.clone();
    engine.process(&mut left, &mut right);
    left
}

/// One recording of 440 Hz at the key of 440 Hz.
fn simple(looped: Option<[usize; 2]>, fastest: f32) -> Multisample {
    let recording = Recording::new(&sine(440.0, 44_100.0, 1.0), 44_100.0, looped, fastest);
    let zone = Zone {
        root: 69.0,
        ..Zone::default()
    };
    Multisample::new(vec![recording], vec![zone])
}

/// Amplitude of a tone in the middle of `sound`.
fn tone(sound: &[f32], hertz: f32) -> f32 {
    let n = sound.len() as f64;
    let (mut a, mut b) = (0.0, 0.0);
    for (i, x) in sound.iter().enumerate() {
        let window = 1.0 - (i as f64 / n * std::f64::consts::TAU).cos();
        let angle = i as f64 * f64::from(hertz / RATE) * std::f64::consts::TAU;
        a += f64::from(*x) * window * angle.cos();
        b += f64::from(*x) * window * angle.sin();
    }
    (2.0 * a.hypot(b) / n) as f32
}

fn level(sound: &[f32]) -> f32 {
    (sound.iter().map(|x| x * x).sum::<f32>() / sound.len() as f32).sqrt()
}

fn part(sound: &[f32], from: f32, to: f32) -> &[f32] {
    &sound[(from * RATE) as usize..(to * RATE) as usize]
}

/// Largest second difference: a click makes it jump.
fn roughness(sound: &[f32]) -> f32 {
    let bends = sound.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs());
    bends.fold(0.0, f32::max)
}

#[test]
fn keys_change_the_pitch_and_nothing_else_is_heard() {
    for (key, hertz) in [(57, 220.0), (69, 440.0), (81, 880.0), (105, 3_520.0)] {
        let mut engine = engine(simple(Some([0, 44_100]), 10.0), patch(|_| {}));
        engine.note_on(key, 1.0);
        let sound = render(&mut engine, 1.0);
        let sound = part(&sound, 0.2, 0.9);
        let wanted = tone(sound, hertz);
        assert!(wanted > 0.05, "{key}: {wanted}");
        // A pure tone has this level; whatever else there is adds to it.
        let rest = level(sound).powi(2) - 0.5 * wanted * wanted;
        assert!(rest < 1.0e-5 * wanted * wanted, "{key}: {rest}");
    }
}

#[test]
fn octave_and_semitones_choose_other_recordings() {
    let recordings = [440.0, 1_000.0].map(|h| Recording::new(&sine(h, RATE, 0.5), RATE, None, 1.0));
    let zone = |recording, keys, root| Zone {
        recording,
        keys,
        root,
        ..Zone::default()
    };
    let zones = vec![zone(0, 0..=80, 69.0), zone(1, 81..=127, 81.0)];
    let m = Multisample::new(recordings.to_vec(), zones);
    let mut engine = engine(m, patch(|o| o.semitones = 12));
    engine.note_on(69, 1.0);
    let sound = render(&mut engine, 0.4);
    assert!(tone(&sound, 1_000.0) > 20.0 * tone(&sound, 880.0));
}

#[test]
fn a_glide_keeps_the_recording_of_the_played_key() {
    let recordings = [300.0, 2_000.0].map(|h| Recording::new(&sine(h, RATE, 1.0), RATE, None, 1.0));
    let zone = |recording, keys| Zone {
        recording,
        keys,
        tracking: 0.0,
        ..Zone::default()
    };
    let zones = vec![zone(0, 0..=37), zone(1, 38..=127)];
    let m = Multisample::new(recordings.to_vec(), zones);
    // Over a note that has ended, and over one that still sounds.
    for pause in [1.0, 0.0] {
        let mut p = patch(|_| {});
        p.voicing.glide_seconds = 0.2;
        p.voicing.glide_always = true;
        p.voicing.mono = pause == 0.0;
        let mut engine = engine(m.clone(), p);
        engine.note_on(36, 1.0);
        render(&mut engine, 0.1);
        engine.note_off(36);
        render(&mut engine, pause);
        engine.note_on(38, 1.0);
        render(&mut engine, 0.25);
        let sound = render(&mut engine, 0.2);
        let (right, wrong) = (tone(&sound, 2_000.0), tone(&sound, 300.0));
        assert!(right > 0.05 && right > 20.0 * wrong, "{right} {wrong}");
    }
}

#[test]
fn high_keys_do_not_whistle() {
    // A bright recording five octaves above its key: everything would fold back.
    let sound: Vec<[f32; 2]> = (0..48_000)
        .map(|i| [0.3 * ((i * 440 % 48_000) as f32 / 24_000.0 - 1.0); 2])
        .collect();
    let recording = Recording::new(&sound, RATE, Some([0, 48_000]), 40.0);
    let zone = Zone {
        root: 69.0,
        ..Zone::default()
    };
    let m = Multisample::new(vec![recording], vec![zone]);
    let mut engine = engine(m, patch(|_| {}));
    engine.note_on(100, 1.0);
    let sound = render(&mut engine, 1.0);
    let sound = part(&sound, 0.2, 0.9);
    let base = 440.0 * (31.0_f32 / 12.0).exp2();
    let loud = tone(sound, base);
    for i in 1..40 {
        // Between the harmonics.
        let hertz = (i as f32 + 0.37) * 500.0;
        let near = (hertz / base - (hertz / base).round()).abs() * base;
        if near > 60.0 && hertz < 17_000.0 {
            let other = tone(sound, hertz);
            assert!(other < 0.003 * loud, "{hertz}: {other} of {loud}");
        }
    }
}

#[test]
fn loops_ends_and_pressing_again_make_no_click() {
    let smooth = roughness(&{
        let mut engine = engine(simple(None, 1.0), patch(|_| {}));
        engine.note_on(69, 1.0);
        render(&mut engine, 0.5)[2_400..].to_vec()
    });
    // 22 cycles of 440 Hz.
    let looped = Some([4_410, 4_410 + 2_205]);
    let mut looping = engine(simple(looped, 1.0), patch(|_| {}));
    looping.note_on(69, 1.0);
    let sound = render(&mut looping, 3.0);
    assert!(level(part(&sound, 2.5, 3.0)) > 0.05, "it goes on");
    assert!(roughness(&sound[2_400..]) < 1.5 * smooth);
    // Two octaves up a version with fewer samples plays, and a zone may start in its loop.
    let recording = Recording::new(&sine(440.0, 44_100.0, 1.0), 44_100.0, looped, 5.0);
    let zone = Zone {
        root: 69.0,
        start: 5_500,
        ..Zone::default()
    };
    let mut high = engine(Multisample::new(vec![recording], vec![zone]), patch(|_| {}));
    high.note_on(93, 1.0);
    let sound = render(&mut high, 2.0);
    let whole = level(part(&sound, 0.1, 2.0));
    for i in 1..180 {
        let at = i as f32 * 0.01;
        let here = level(part(&sound, at, at + 0.01));
        assert!((here / whole - 1.0).abs() < 0.05, "{at}: {here} of {whole}");
    }
    // Four times as high bends 16 times as much.
    assert!(roughness(&sound[2_400..]) < 1.2 * 16.0 * smooth);
    // Cut in the middle of a wave.
    let mut once = engine(simple(None, 1.0), patch(|_| {}));
    once.note_on(70, 1.0);
    let sound = render(&mut once, 1.2);
    assert!(level(part(&sound, 1.0, 1.2)) < 1.0e-4, "it ends");
    assert!(roughness(&sound[2_400..]) < 5.0 * smooth, "a short fade");
}

#[test]
fn unison_and_layers_are_not_much_louder() {
    let one = |unison| {
        let mut engine = engine(simple(None, 1.0), patch(|o| o.unison = unison));
        engine.note_on(69, 1.0);
        level(part(&render(&mut engine, 0.5), 0.1, 0.5))
    };
    let single = one(1);
    for unison in [2, 5, 16] {
        let more = one(unison) / single;
        assert!((0.3..2.0).contains(&more), "{unison}: {more}");
    }
}

#[test]
fn a_held_note_that_gets_too_high_fades_out() {
    let mut sound = patch(|_| {});
    let mut engine = engine(simple(Some([0, 44_100]), 1.0), sound);
    engine.note_on(69, 1.0);
    let before = render(&mut engine, 0.3);
    sound.oscillators[0].semitones = 12;
    sound.oscillators[0].octave = 1;
    engine.set_patch(sound);
    let after = render(&mut engine, 0.3);
    assert!(roughness(&after) < 20.0 * roughness(&before[2_400..]));
}

#[test]
fn turns_change_with_every_note_and_velocity_chooses() {
    let hertz = [440.0, 900.0, 1_500.0];
    let recordings = hertz.map(|h| Recording::new(&sine(h, RATE, 0.5), RATE, None, 1.0));
    let zone = |recording, velocities, turns| Zone {
        recording,
        velocities,
        turns,
        root: 69.0,
        ..Zone::default()
    };
    let zones = vec![
        zone(0, 0..=100, [2, 0]),
        zone(1, 0..=100, [2, 1]),
        zone(2, 101..=127, [1, 0]),
    ];
    let m = Multisample::new(recordings.to_vec(), zones);
    let mut engine = engine(m, patch(|_| {}));
    let mut loudest = |velocity: f32| {
        engine.note_on(69, velocity);
        let sound = render(&mut engine, 0.3);
        engine.note_off(69);
        render(&mut engine, 0.5);
        let tones = hertz.map(|h| tone(&sound, h));
        (0..3).max_by(|a, b| tones[*a].total_cmp(&tones[*b]))
    };
    let (a, b, c) = (loudest(0.5), loudest(0.5), loudest(0.5));
    assert!(
        a != b && a == c && a < Some(2) && b < Some(2),
        "{a:?} {b:?}"
    );
    assert_eq!(loudest(1.0), Some(2));
}

#[test]
fn another_instrument_can_be_chosen_while_a_note_sounds() {
    let mut engine = engine(simple(Some([0, 44_100]), 1.0), patch(|_| {}));
    engine.note_on(69, 1.0);
    let before = render(&mut engine, 0.3);
    for other in [Some(Arc::new(simple(None, 1.0))), None] {
        let all = [other, None, None];
        engine.set_own_sounds(OwnSounds {
            instruments: Some(&all),
            ..OwnSounds::default()
        });
        let sound = render(&mut engine, 0.3);
        let more = roughness(&sound) / roughness(&before[2_400..]);
        // Faded out within a block of 32 samples; cut off it would be over 100.
        assert!(more < 15.0, "{more}");
    }
    assert!(level(&render(&mut engine, 0.1)) < 1.0e-4);
}
