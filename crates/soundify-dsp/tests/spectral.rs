//! Recordings played as a bundle of tones.

use std::sync::Arc;

use soundify_dsp::*;

const RATE: f32 = 48_000.0;

fn patch(change: impl Fn(&mut OscillatorSettings)) -> Patch {
    let off = OscillatorSettings {
        enabled: false,
        ..OscillatorSettings::plain(0)
    };
    let mut on = OscillatorSettings {
        kind: 3,
        ..OscillatorSettings::plain(0)
    };
    // The key of 440 Hz.
    on.sample.root = 69.0;
    on.sample.scan = 1.0;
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

/// One second: 440 Hz with two harmonics, and 660 Hz instead in the second half.
fn recording() -> Vec<[f32; 2]> {
    let mut phase = 0.0_f64;
    let at = |i: usize| {
        phase += if i < 24_000 { 440.0 } else { 660.0 } / f64::from(RATE);
        let wave = |k: f64| (phase * k * std::f64::consts::TAU).sin() as f32 / k as f32;
        [0.3 * (wave(1.0) + wave(2.0) + wave(3.0)); 2]
    };
    (0..48_000).map(at).collect()
}

fn play(sound: &[[f32; 2]], patch: Patch, key: u8, seconds: f32) -> Vec<f32> {
    let mut engine = Engine::new(factory_library(), RATE, patch);
    let sample = Arc::new(Sample::new(sound, RATE));
    engine.set_own_samples(&[Some(sample), None, None]);
    engine.note_on(key, 1.0);
    let mut left = vec![0.0; (seconds * RATE) as usize];
    let mut right = left.clone();
    engine.process(&mut left, &mut right);
    left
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

fn part(sound: &[f32], from: f32, to: f32) -> &[f32] {
    &sound[(from * RATE) as usize..(to * RATE) as usize]
}

#[test]
fn at_its_own_key_and_speed_it_sounds_like_the_recording() {
    let sound = recording();
    let spectral = play(&sound, patch(|_| {}), 69, 0.45);
    let plain = play(&sound, patch(|o| o.kind = 1), 69, 0.45);
    for hertz in [440.0, 880.0, 1_320.0] {
        let [a, b] = [&spectral, &plain].map(|s| tone(part(s, 0.1, 0.4), hertz));
        assert!((a / b - 1.0).abs() < 0.03, "{hertz}: {a} and {b}");
    }
}

#[test]
fn time_and_pitch_are_independent() {
    let sound = recording();
    // Half as fast, an octave up: the change comes after one second instead of half of one.
    let slow = play(&sound, patch(|o| o.sample.scan = 0.5), 81, 1.9);
    let first = part(&slow, 0.2, 0.8);
    let second = part(&slow, 1.2, 1.8);
    assert!(tone(first, 880.0) > 20.0 * tone(first, 1_320.0));
    assert!(tone(second, 1_320.0) > 20.0 * tone(second, 880.0));
    // Standing still it goes on for ever, at the place START says.
    let frozen = |start| {
        let settings = patch(|o| (o.sample.scan, o.sample.start) = (0.0, start));
        play(&sound, settings, 69, 3.0)
    };
    assert!(tone(part(&frozen(0.25), 2.5, 2.9), 440.0) > 0.05);
    assert!(tone(part(&frozen(0.75), 2.5, 2.9), 660.0) > 0.05);
    // Once is over at the end.
    let once = play(&sound, patch(|_| {}), 69, 1.3);
    assert!(part(&once, 1.1, 1.3).iter().all(|x| x.abs() < 1.0e-4));
    // Backwards the end comes first.
    let back = play(&sound, patch(|o| o.sample.loop_mode = 3), 69, 0.45);
    assert!(tone(part(&back, 0.1, 0.4), 660.0) > 20.0 * tone(part(&back, 0.1, 0.4), 440.0));
}

#[test]
fn tones_are_bent_away_from_their_places() {
    let sound = recording();
    let bent = |stretch: f32, shift: f32| {
        let settings = patch(|o| (o.sample.stretch, o.sample.shift) = (stretch, shift));
        let sound = play(&sound, settings, 69, 0.45);
        move |hertz| tone(part(&sound, 0.1, 0.4), hertz)
    };
    // The first stays, the second goes to twice the distance in octaves.
    let far = bent(1.0, 0.0);
    assert!(far(440.0) > 0.05 && far(1_760.0) > 0.02 && far(880.0) < 0.002);
    let moved = bent(0.0, 0.5);
    assert!(moved(660.0) > 0.05 && moved(1_100.0) > 0.02 && moved(440.0) < 0.002);
}

#[test]
fn soft_tones_can_be_left_out_and_tones_can_hang_on() {
    let sound = recording();
    let loudest = play(&sound, patch(|o| o.sample.clean = 1.0), 69, 0.45);
    let loudest = part(&loudest, 0.1, 0.4);
    assert!(tone(loudest, 440.0) > 0.05 && tone(loudest, 1_320.0) < 0.002);
    let smeared = play(&sound, patch(|o| o.sample.smear = 0.8), 69, 1.5);
    assert!(part(&smeared, 1.1, 1.2).iter().any(|x| x.abs() > 0.02));
}

#[test]
fn nothing_folds_back_and_nothing_clicks() {
    let sound = recording();
    // Far beyond half the sample rate, with everything moving the tones.
    let settings = patch(|o| (o.sample.stretch, o.octave) = (1.0, 3));
    let high = play(&sound, settings, 104, 0.4);
    let high = part(&high, 0.1, 0.4);
    let highest = 440.0 * ((104.0_f32 - 69.0) / 12.0 + 3.0).exp2();
    assert!(highest > 0.5 * RATE, "even the lowest tone is too high");
    assert!(high.iter().all(|x| x.abs() < 1.0e-4));

    // A pure tone that starts over and over: any jump would show as a large step.
    let sine = |i: usize| [0.5 * (i as f32 * 220.0 / RATE * std::f32::consts::TAU).sin(); 2];
    let sine: Vec<_> = (0..20_000).map(sine).collect();
    let looped = patch(|o| (o.sample.loop_mode, o.sample.end) = (1, 0.7));
    let looped = play(&sine, looped, 57, 2.0);
    let looped = &looped[2_000..];
    let peak = looped.iter().fold(0.0_f32, |p, x| p.max(x.abs()));
    let step = looped
        .windows(2)
        .fold(0.0_f32, |p, w| p.max((w[1] - w[0]).abs()));
    let steepest = peak * 220.0 / RATE * std::f32::consts::TAU;
    assert!(step < 1.5 * steepest, "{step} against {steepest}");
}

#[test]
fn pressing_a_key_again_does_not_click() {
    let sine = |i: usize| [0.5 * (i as f32 * 220.0 / RATE * std::f32::consts::TAU).sin(); 2];
    let sine: Vec<_> = (0..48_000).map(sine).collect();
    let mut engine = Engine::new(factory_library(), RATE, patch(|o| o.sample.loop_mode = 1));
    engine.set_own_samples(&[Some(Arc::new(Sample::new(&sine, RATE))), None, None]);
    let (mut sound, mut other) = (vec![0.0; 24_000], vec![0.0; 24_000]);
    for (left, right) in sound.chunks_mut(3_000).zip(other.chunks_mut(3_000)) {
        engine.note_on(57, 1.0);
        engine.process(left, right);
    }
    let sound = &sound[1_000..];
    let peak = sound.iter().fold(0.0_f32, |p, x| p.max(x.abs()));
    let step = sound
        .windows(2)
        .fold(0.0_f32, |p, w| p.max((w[1] - w[0]).abs()));
    // A fade within one control block is steeper than the tone, but no jump.
    assert!(peak > 0.05 && step < 0.12 * peak, "{step} of {peak}");
}

#[test]
fn time_can_also_run_backwards() {
    let sound = recording();
    for mode in [0, 3] {
        let settings = patch(|o| (o.sample.scan, o.sample.loop_mode) = (-1.0, mode));
        let out = play(&sound, settings, 69, 0.45);
        let first = if mode == 0 { 660.0 } else { 440.0 };
        assert!(tone(part(&out, 0.1, 0.4), first) > 0.05, "{mode}");
    }
}

#[test]
fn wild_settings_stay_harmless() {
    let sound = recording();
    for (i, unison) in [1, 2, 3, 16].into_iter().enumerate() {
        for mode in 0..4 {
            let settings = patch(|o| {
                o.unison = unison;
                o.detune_cents = 100.0;
                o.blend = 1.0;
                o.sample.loop_mode = mode;
                o.sample.scan = [2.0, -2.0, 0.0, -1.0][i];
                o.sample.loop_start = 0.9;
                o.sample.end = 0.1;
                o.sample.stretch = [1.0, -1.0, 0.3, 0.0][mode];
                o.sample.shift = -4.0;
                o.sample.smear = 0.5;
            });
            let out = play(&sound, settings, 127 - 40 * i as u8, 0.5);
            assert!(out.iter().all(|x| x.is_finite() && x.abs() < 4.0));
        }
    }
}
