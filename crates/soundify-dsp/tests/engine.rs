//! Behaviour of the whole engine, measured on its output.

use std::sync::Arc;

use realfft::RealFftPlanner;
use soundify_dsp::*;

const RATE: f32 = 48_000.0;

fn oscillator() -> OscillatorSettings {
    OscillatorSettings {
        enabled: true,
        table: 0,
        own_table: false,
        position: 2.0 / 3.0, // saw: the richest basic shape
        warp: WarpMode::Off,
        warp_amount: 0.0,
        warp_2: WarpMode::Off,
        warp_2_amount: 0.0,
        octave: 0,
        semitones: 0,
        fine_cents: 0.0,
        pitch: 0.0,
        unison: 1,
        detune_cents: 20.0,
        blend: 1.0,
        width: 1.0,
        pan: 0.0,
        level: 1.0,
        kind: 0,
        sample: SampleSettings::default(),
    }
}

/// One plain saw oscillator that holds its level.
fn patch() -> Patch {
    let off = OscillatorSettings {
        enabled: false,
        ..oscillator()
    };
    Patch {
        oscillators: [oscillator(), off, off],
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
            attack: 0.001,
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

fn engine(patch: Patch) -> Engine {
    Engine::new(factory_library(), RATE, patch)
}

fn render(engine: &mut Engine, samples: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (vec![9.0; samples], vec![9.0; samples]);
    engine.process(&mut l, &mut r);
    (l, r)
}

fn peak(s: &[f32]) -> f32 {
    s.iter().fold(0.0, |p, s| p.max(s.abs()))
}

fn largest_step(s: &[f32]) -> f32 {
    s.windows(2).fold(0.0, |p, w| p.max((w[1] - w[0]).abs()))
}

fn hz(note: u8) -> f32 {
    440.0 * ((f32::from(note) - 69.0) / 12.0).exp2()
}

/// Magnitudes of a Blackman-Harris windowed FFT; one bin is `RATE / samples.len()` wide.
fn spectrum(samples: &[f32]) -> Vec<f32> {
    let n = samples.len();
    let mut input: Vec<f32> = samples
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let x = i as f32 / n as f32 * std::f32::consts::TAU;
            s * (0.35875 - 0.48829 * x.cos() + 0.14128 * (2.0 * x).cos()
                - 0.01168 * (3.0 * x).cos())
        })
        .collect();
    let fft = RealFftPlanner::new().plan_fft_forward(n);
    let mut bins = fft.make_output_vec();
    fft.process(&mut input, &mut bins).unwrap();
    bins.iter().map(|b| b.norm()).collect()
}

/// Loudest partial that is not a harmonic of `note`, in dB below the loudest one.
fn worst_alias_db(patch: Patch, note: u8) -> f32 {
    worst_alias(patch, &None, note)
}

/// The same with an own table for oscillator A.
fn worst_alias(patch: Patch, own: &Option<Arc<Wavetable>>, note: u8) -> f32 {
    let mut e = engine(patch);
    e.set_own_tables(&[own.clone(), None, None]);
    worst_alias_of(&mut e, note, note)
}

/// The same for any engine: `note` is pressed, `sounding` is heard.
fn worst_alias_of(e: &mut Engine, note: u8, sounding: u8) -> f32 {
    e.note_on(note, 1.0);
    render(e, 4_800);
    let (l, _) = render(e, 1 << 15);
    let bins = spectrum(&l);
    let per_bin = RATE / l.len() as f32;
    let loudest = bins.iter().fold(0.0_f32, |p, b| p.max(*b));
    let worst = bins
        .iter()
        .enumerate()
        .skip(8)
        .filter(|(i, _)| {
            let harmonic = *i as f32 * per_bin / hz(sounding);
            // What folds back between 20 and 24 kHz is not heard.
            *i as f32 * per_bin < 20_000.0
                && (harmonic - harmonic.round()).abs() * hz(sounding) > 6.0 * per_bin
        })
        .fold(0.0_f32, |p, (_, b)| p.max(*b));
    20.0 * (worst / loudest).log10()
}

#[test]
fn no_note_of_a_saw_has_audible_aliasing() {
    for note in (21..=127).step_by(5) {
        let db = worst_alias_db(patch(), note);
        assert!(db < -78.0, "note {note}: alias at {db:.1} dB");
    }
}

#[test]
fn a_note_raised_by_modulation_has_no_audible_aliasing() {
    for note in (24..=96).step_by(9) {
        let mut e = engine(patch());
        let mut modulation = Modulation {
            adjust: |p, _, position| p.oscillators[0].octave = (position * 3.0).round() as i32,
            ..Modulation::default()
        };
        modulation.routes[0] = Some(Route {
            via: None,
            curve: 0.0,
            source: ModSource::Velocity,
            target: 0,
            part: Part::Oscillator(0),
            position: 0.0,
            depth: 1.0,
            bipolar: false,
        });
        e.set_modulation(modulation);
        let db = worst_alias_of(&mut e, note, note + 36);
        assert!(db < -78.0, "note {note}: alias at {db:.1} dB");
    }
}

/// A saw with a warp mode.
fn warped(mode: usize, amount: f32) -> Patch {
    let mut p = patch();
    p.oscillators[0].warp = WarpMode::from_index(mode);
    p.oscillators[0].warp_amount = amount;
    p
}

#[test]
fn no_warp_mode_has_audible_aliasing() {
    let mut worst = Vec::new();
    for (mode, name) in WARP_MODES.iter().enumerate().skip(1) {
        // FM is harmonic only if the pitches of both oscillators are related: here equal.
        let limit = match *name {
            "FM" => -60.0,
            // Narrow pulses have no loud partial that could hide anything.
            "PWM" | "Sync" => -65.0,
            // Only equally loud high harmonics are left; see the own table below.
            "High Pass" => -54.0,
            _ => -72.0,
        };
        for amount in [0.0, 0.35, 1.0] {
            for note in [28, 45, 60, 77, 96, 111] {
                for modulator in [0.0, 2.0 / 3.0] {
                    let mut p = warped(mode, amount);
                    p.oscillators[1].position = modulator;
                    let db = worst_alias_db(p, note);
                    if db > limit {
                        worst.push(format!(
                            "{name} {amount} {note} mod {modulator:.1}: {db:.1}"
                        ));
                    }
                }
            }
        }
    }
    assert!(worst.is_empty(), "{worst:#?}");
}

#[test]
fn two_warps_together_have_no_audible_aliasing() {
    for (first, second) in [
        (6, 12),
        (12, 6),
        (8, 18),
        (7, 11),
        (7, 19),
        (16, 7),
        (5, 15),
    ] {
        for note in [28, 45, 60, 77, 96] {
            let mut p = warped(first, 0.6);
            p.oscillators[0].warp_2 = WarpMode::from_index(second);
            p.oscillators[0].warp_2_amount = 0.6;
            let db = worst_alias_db(p, note);
            let names = [first, second].map(|i| WARP_MODES[i]);
            println!("{names:?}, note {note}: {db:.1} dB");
            assert!(db < -58.0, "{names:?}, note {note}: {db:.1} dB");
        }
    }
}

#[test]
fn an_fm_modulator_far_above_the_note_has_no_audible_aliasing() {
    for (octave, semitones) in [(1, 0), (2, 0), (3, 0), (4, 0), (4, 12)] {
        for note in [60, 72, 84, 93, 100, 102, 108, 114] {
            let mut p = warped(7, 1.0);
            // Sines, so that the loudest wrong tones are not hidden.
            p.oscillators[0].position = 0.0;
            p.oscillators[1].position = 0.0;
            p.oscillators[1].octave = octave;
            p.oscillators[1].semitones = semitones;
            let db = worst_alias_db(p, note);
            assert!(db < -60.0, "note {note}, +{octave}/{semitones}: {db:.1} dB");
        }
    }
}

#[test]
fn fm_keeps_the_treble_with_few_and_wide_unison_voices() {
    let treble = |mode: usize| {
        let mut p = warped(mode, 0.0);
        p.oscillators[0].unison = 2;
        p.oscillators[0].detune_cents = 100.0;
        let mut e = engine(p);
        e.note_on(60, 1.0);
        render(&mut e, 9_600);
        let bins = spectrum(&render(&mut e, 1 << 14).0);
        let bin = |hz: f32| (hz / RATE * (1 << 14) as f32) as usize;
        bins[bin(13_500.0)..bin(18_000.0)]
            .iter()
            .map(|b| b * b)
            .sum::<f32>()
    };
    let (plain, fm) = (treble(0), treble(7));
    assert!((fm / plain - 1.0).abs() < 0.1, "{plain} {fm}");
}

#[test]
fn notes_are_in_tune() {
    for note in [33, 57, 69, 93] {
        let mut e = engine(Patch {
            oscillators: [
                OscillatorSettings {
                    position: 0.0,
                    ..oscillator()
                },
                patch().oscillators[1],
                patch().oscillators[2],
            ],
            ..patch()
        });
        e.note_on(note, 1.0);
        render(&mut e, 4_800);
        let (l, _) = render(&mut e, RATE as usize);
        let cycles = l.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f32;
        assert!((cycles - hz(note)).abs() <= 1.0, "note {note}: {cycles} Hz");
    }
}

#[test]
fn silence_without_notes_and_after_the_release() {
    let mut e = engine(patch());
    assert_eq!(peak(&render(&mut e, 1_000).0), 0.0);
    e.note_on(60, 1.0);
    assert!(peak(&render(&mut e, 4_800).0) > 0.1);
    assert_eq!(e.active_voices(), 1);
    e.note_off(60);
    render(&mut e, 9_600);
    assert_eq!(e.active_voices(), 0);
    assert_eq!(peak(&render(&mut e, 1_000).0), 0.0);
}

#[test]
fn more_notes_than_voices_drop_the_oldest() {
    let mut e = engine(patch());
    for note in 40..60 {
        e.note_on(note, 0.8);
        render(&mut e, 64);
    }
    assert_eq!(e.active_voices(), MAX_VOICES);
    // The first four were dropped, the last ones still hold.
    for note in 44..60 {
        e.note_off(note);
    }
    render(&mut e, 9_600);
    assert_eq!(e.active_voices(), 0);
}

#[test]
fn a_repeated_note_uses_one_voice() {
    let mut e = engine(patch());
    for _ in 0..5 {
        e.note_on(60, 1.0);
        render(&mut e, 100);
        e.note_off(60);
        render(&mut e, 100);
    }
    assert_eq!(e.active_voices(), 1);
}

#[test]
fn adding_unison_voices_to_a_held_note_does_not_get_louder() {
    let mut p = patch();
    p.oscillators[0].width = 0.0;
    p.oscillators[0].detune_cents = 0.0;
    let mut e = engine(p);
    e.note_on(60, 1.0);
    let before = peak(&render(&mut e, 4_800).0);
    p.oscillators[0].unison = 16;
    e.set_patch(p);
    let after = peak(&render(&mut e, 9_600).0);
    assert!(after < before * 2.0, "{before} -> {after}");
}

/// Musiton sends every note to CLAP plugins twice, as a CLAP and as a MIDI event.
#[test]
fn a_note_that_arrives_twice_at_once_sounds_like_one() {
    let mut p = patch();
    p.oscillators[0].unison = 5;
    let play = |times: usize| {
        let mut e = engine(p);
        for _ in 0..times {
            e.note_on(60, 0.8);
        }
        render(&mut e, 2_000)
    };
    assert_eq!(play(1), play(2));
}

#[test]
fn the_block_size_of_the_host_does_not_change_the_sound() {
    let play = |size: usize| {
        let mut p = warped(7, 0.4);
        p.oscillators[1].enabled = true;
        p.oscillators[1].warp = WarpMode::Sync;
        p.oscillators[1].warp_amount = 0.3;
        let mut e = engine(p);
        e.note_on(50, 1.0);
        let mut out = Vec::new();
        while out.len() < 9_600 {
            out.extend(render(&mut e, size.min(9_600 - out.len())).0);
        }
        out
    };
    let reference = play(9_600);
    for size in [1, 17, 64, 480] {
        let other = play(size);
        let worst = reference
            .iter()
            .zip(&other)
            .fold(0.0_f32, |p, (a, b)| p.max((a - b).abs()));
        assert!(worst < 1.0e-4, "blocks of {size}: {worst}");
    }
}

/// A sine is smooth, so any click shows as a large step between samples.
fn smooth_patch() -> Patch {
    let mut p = patch();
    p.oscillators[0].position = 0.0;
    p.oscillators[1].position = 0.0;
    p
}

fn assert_no_click(name: &str, change: impl Fn(&mut Engine)) {
    let mut e = engine(smooth_patch());
    e.note_on(45, 1.0);
    let normal = largest_step(&render(&mut e, 4_800).0);
    let mut out = render(&mut e, 1_003).0;
    change(&mut e);
    out.extend(render(&mut e, 4_800).0);
    // The new sound may have steeper waves of its own.
    let normal = normal.max(largest_step(&render(&mut e, 4_800).0));
    let step = largest_step(&out);
    assert!(step < normal * 1.5, "{name}: step {step}, normal {normal}");
}

#[test]
fn changing_settings_while_a_note_plays_does_not_click() {
    let change = |f: fn(&mut Patch)| {
        move |e: &mut Engine| {
            let mut p = smooth_patch();
            f(&mut p);
            e.set_patch(p);
        }
    };
    assert_no_click("master", change(|p| p.master_gain = 0.0));
    assert_no_click("level", change(|p| p.oscillators[0].level = 0.0));
    assert_no_click("off", change(|p| p.oscillators[0].enabled = false));
    assert_no_click("pan", change(|p| p.oscillators[0].pan = 1.0));
    assert_no_click(
        "second oscillator",
        change(|p| p.oscillators[1].enabled = true),
    );
    assert_no_click("sub on", change(|p| p.sub.enabled = true));
    assert_no_click("table", change(|p| p.oscillators[0].table = 2));
}

#[test]
fn warp_changes_and_modes_do_not_click() {
    for mode in 1..WARP_MODES.len() {
        let mode = WarpMode::from_index(mode);
        // A sine stays free of steps in these modes; PWM and Sync have edges of their own.
        if matches!(mode, WarpMode::Pwm | WarpMode::Sync) {
            continue;
        }
        let set = move |amount: f32| {
            move |e: &mut Engine| {
                let mut p = smooth_patch();
                p.oscillators[0].warp = mode;
                p.oscillators[0].warp_amount = amount;
                e.set_patch(p);
            }
        };
        assert_no_click(&format!("{mode:?} on"), set(0.5));
        assert_no_click(&format!("{mode:?} at zero"), set(0.0));
    }
}

/// Loudest tone between 2 and 10 kHz while a knob moves, in dB below the loudest of all.
fn clicks_db(patch: Patch, note: u8, change: impl Fn(&mut Patch, f32)) -> f32 {
    let mut e = engine(patch);
    e.note_on(note, 1.0);
    render(&mut e, 4_800);
    let mut out = Vec::new();
    for i in 0..512 {
        let mut p = patch;
        change(&mut p, i as f32 / 512.0);
        e.set_patch(p);
        out.extend(render(&mut e, 32).0);
    }
    let bins = spectrum(&out);
    let bin = |hz: f32| (hz / RATE * out.len() as f32) as usize;
    let loudest = bins.iter().fold(0.0_f32, |p, b| p.max(*b));
    let clicks = peak(&bins[bin(2_000.0)..bin(10_000.0)]);
    20.0 * (clicks / loudest).log10()
}

#[test]
fn the_pitch_of_a_high_fm_modulator_moves_without_clicks() {
    // A low sine with a modulator between 18.8 and 21 kHz: nothing belongs in the middle.
    let mut p = warped(7, 1.0);
    p.oscillators[0].position = 0.0;
    p.oscillators[1].position = 0.0;
    p.oscillators[0].octave = -3;
    p.oscillators[1].octave = 4;
    p.oscillators[1].semitones = 12;
    let db = clicks_db(p, 75, |p, t| {
        p.oscillators[1].fine_cents = 100.0 * (t * 60.0).sin();
    });
    assert!(db < -85.0, "{db:.1} dB");
}

#[test]
fn a_tone_that_leaves_the_audible_range_fades_out() {
    // A sine at 22 kHz that is tuned up beyond half the sample rate and back.
    let mut p = smooth_patch();
    p.oscillators[0].octave = 2;
    let db = clicks_db(p, 113, |p, t| {
        p.oscillators[0].fine_cents = 100.0 * (t * 40.0).sin();
        p.oscillators[0].semitones = 1;
    });
    assert!(db < -50.0, "{db:.1} dB");
}

/// The pitch in Hz of a sine, by its zero crossings.
fn sine_hz(s: &[f32]) -> f32 {
    let up = |w: &[f32]| w[0] < 0.0 && w[1] >= 0.0;
    let places = s.windows(2).enumerate().filter(|(_, w)| up(w));
    let places: Vec<f32> = places
        .map(|(i, w)| i as f32 + w[0] / (w[0] - w[1]))
        .collect();
    (places.len() - 1) as f32 * RATE / (places[places.len() - 1] - places[0])
}

fn one_at_a_time(voicing: VoicingSettings) -> Engine {
    let mut p = patch();
    p.oscillators[0].position = 0.0;
    p.voicing = VoicingSettings {
        mono: true,
        ..voicing
    };
    engine(p)
}

#[test]
fn mono_plays_the_newest_held_key_and_goes_back() {
    for legato in [false, true] {
        let mut e = one_at_a_time(VoicingSettings {
            legato,
            ..Default::default()
        });
        let mut play = |change: &dyn Fn(&mut Engine), hz: f32| {
            change(&mut e);
            render(&mut e, 4_800);
            let (l, _) = render(&mut e, 9_600);
            assert_eq!(e.active_voices(), 1);
            assert!(
                (sine_hz(&l) / hz - 1.0).abs() < 2.0e-3,
                "{} {hz}",
                sine_hz(&l)
            );
        };
        play(&|e| e.note_on(60, 1.0), hz(60));
        play(&|e| e.note_on(67, 1.0), hz(67));
        play(&|e| e.note_off(60), hz(67));
        play(&|e| e.note_on(72, 1.0), hz(72));
        play(&|e| e.note_off(72), hz(67));
        // The pedal keeps the last one; coming up, the held one is back.
        play(&|e| e.set_sustain(true), hz(67));
        play(&|e| e.note_on(64, 1.0), hz(64));
        play(&|e| e.note_off(64), hz(64));
        play(&|e| e.set_sustain(false), hz(67));
        e.note_off(67);
        render(&mut e, 48_000);
        assert_eq!(e.active_voices(), 0);
    }
}

#[test]
fn only_without_legato_the_envelope_starts_again() {
    let loudness = |legato| {
        let mut e = one_at_a_time(VoicingSettings {
            legato,
            ..Default::default()
        });
        let mut p = one_at_a_time_patch(legato);
        p.amp_envelope.decay = 0.05;
        p.amp_envelope.sustain = 0.1;
        e.set_patch(p);
        e.note_on(60, 1.0);
        render(&mut e, 24_000);
        e.note_on(62, 1.0);
        peak(&render(&mut e, 4_800).0)
    };
    assert!(loudness(false) > 4.0 * loudness(true));
}

fn one_at_a_time_patch(legato: bool) -> Patch {
    let mut p = patch();
    p.oscillators[0].position = 0.0;
    p.voicing = VoicingSettings {
        mono: true,
        legato,
        ..Default::default()
    };
    p
}

#[test]
fn glides_reach_the_note_in_time_without_clicks() {
    for (mono, always) in [(true, false), (false, true)] {
        let mut p = one_at_a_time_patch(true);
        p.voicing.mono = mono;
        p.voicing.glide_seconds = 0.5;
        p.voicing.glide_always = always;
        let mut e = engine(p);
        e.note_on(48, 1.0);
        let (first, _) = render(&mut e, 24_000);
        assert!((sine_hz(&first[4_800..]) / hz(48) - 1.0).abs() < 2.0e-3);
        if always {
            e.note_off(48);
            render(&mut e, 24_000);
        }
        e.note_on(60, 1.0);
        let (way, _) = render(&mut e, 24_000);
        // In the middle of the time, in the middle of the way.
        let middle = sine_hz(&way[11_000..13_000]);
        assert!((middle / hz(54) - 1.0).abs() < 0.02, "{middle}");
        assert!(
            largest_step(&way[2_400..]) < 1.2 * peak(&way) * std::f32::consts::TAU * hz(60) / RATE
        );
        let (there, _) = render(&mut e, 9_600);
        assert!((sine_hz(&there) / hz(60) - 1.0).abs() < 2.0e-3);
    }
}

#[test]
fn a_chord_does_not_glide_into_itself_and_mono_can_be_switched_while_playing() {
    let mut p = one_at_a_time_patch(false);
    p.voicing.mono = false;
    p.voicing.glide_seconds = 1.0;
    let mut e = engine(p);
    e.note_on(72, 1.0);
    e.note_on(60, 1.0);
    e.note_off(72);
    render(&mut e, 9_600);
    let (l, _) = render(&mut e, 9_600);
    assert!((sine_hz(&l) / hz(60) - 1.0).abs() < 2.0e-3);
    e.note_on(64, 1.0);
    p.voicing.mono = true;
    e.set_patch(p);
    e.note_on(67, 1.0);
    e.set_sustain(true);
    e.note_off(67);
    render(&mut e, 48_000);
    assert_eq!(e.active_voices(), 1);
    p.voicing.mono = false;
    e.set_patch(p);
    render(&mut e, 4_800);
    assert_eq!(e.active_voices(), 1);
    e.set_sustain(false);
    render(&mut e, 48_000);
    assert_eq!(e.active_voices(), 0);
}

#[test]
fn the_arpeggiator_leaves_no_note_behind_in_mono() {
    let mut e = engine(one_at_a_time_patch(true));
    e.note_on(60, 1.0);
    e.note_on(64, 1.0);
    render(&mut e, 4_800);
    let on = ArpSettings {
        enabled: true,
        ..Default::default()
    };
    e.set_arpeggiator(on);
    render(&mut e, 24_000);
    assert!(e.active_voices() <= 1);
    e.note_off(60);
    e.note_off(64);
    render(&mut e, 48_000);
    assert_eq!(e.active_voices(), 0);
    // And back: held keys play again.
    e.note_on(60, 1.0);
    render(&mut e, 4_800);
    e.set_arpeggiator(ArpSettings::default());
    render(&mut e, 24_000);
    assert_eq!(e.active_voices(), 1);
    e.note_off(60);
    render(&mut e, 48_000);
    assert_eq!(e.active_voices(), 0);
}

#[test]
fn a_key_that_takes_over_a_note_of_the_pedal_holds_it() {
    let mut p = one_at_a_time_patch(true);
    p.voicing.mono = false;
    let mut e = engine(p);
    e.set_sustain(true);
    e.note_on(60, 1.0);
    render(&mut e, 4_800);
    e.note_off(60);
    p.voicing.mono = true;
    e.set_patch(p);
    e.note_on(62, 1.0);
    e.set_sustain(false);
    render(&mut e, 48_000);
    assert_eq!(e.active_voices(), 1);
}

#[test]
fn glides_start_at_the_note_that_was_heard_last() {
    let mut p = one_at_a_time_patch(true);
    p.voicing.mono = false;
    p.voicing.glide_seconds = 1.0;
    // A dead note is younger than the one that goes on in mono.
    let mut e = engine(p);
    e.note_on(48, 1.0);
    e.note_on(84, 1.0);
    e.note_off(84);
    render(&mut e, 48_000);
    p.voicing.mono = true;
    e.set_patch(p);
    e.note_on(50, 1.0);
    render(&mut e, 72_000);
    e.note_on(52, 1.0);
    let start = sine_hz(&render(&mut e, 4_800).0);
    assert!((start / hz(50) - 1.0).abs() < 0.03, "{start}");

    // A short note ends in the middle of its glide.
    p.voicing.mono = false;
    p.voicing.glide_always = true;
    let mut e = engine(p);
    e.note_on(48, 1.0);
    render(&mut e, 4_800);
    e.note_off(48);
    e.note_on(72, 1.0);
    render(&mut e, 4_800);
    e.note_off(72);
    render(&mut e, 48_000);
    e.note_on(72, 1.0);
    let start = sine_hz(&render(&mut e, 4_800).0);
    assert!((start / hz(72) - 1.0).abs() < 0.01, "{start}");

    // A chord whose first key repeats a note that still rings.
    p.amp_envelope.release = 2.0;
    let mut e = engine(p);
    e.note_on(60, 1.0);
    render(&mut e, 4_800);
    e.note_off(60);
    render(&mut e, 4_800);
    e.note_on(60, 1.0);
    e.note_on(67, 1.0);
    p.amp_envelope.release = 0.01;
    e.set_patch(p);
    e.note_off(60);
    render(&mut e, 4_800);
    let start = sine_hz(&render(&mut e, 4_800).0);
    assert!((start / hz(67) - 1.0).abs() < 0.01, "{start}");
}

#[test]
fn fewer_voices_and_no_vibrato_can_be_asked_for() {
    let mut e = engine(patch());
    (40..56).for_each(|n| e.note_on(n, 1.0));
    render(&mut e, 4_800);
    assert_eq!(e.active_voices(), MAX_VOICES);
    e.set_voice_limit(4);
    render(&mut e, 24_000);
    assert_eq!(e.active_voices(), 4);
    (60..70).for_each(|n| e.note_on(n, 1.0));
    render(&mut e, 4_800);
    assert_eq!(e.active_voices(), 4);
    // The only key that is still held stays, wherever it sits.
    let mut e = engine(patch());
    (40..49).for_each(|n| e.note_on(n, 1.0));
    render(&mut e, 4_800);
    (40..48).for_each(|n| e.note_off(n));
    e.set_voice_limit(1);
    render(&mut e, 24_000);
    assert_eq!(e.active_voices(), 1);
    e.note_off(48);
    render(&mut e, 24_000);
    assert_eq!(e.active_voices(), 0);
    let mut p = patch();
    p.oscillators[0].position = 0.0;
    let mut e = engine(p);
    e.set_wheel_vibrato(false);
    e.set_mod_wheel(1.0);
    e.note_on(69, 1.0);
    render(&mut e, 4_800);
    for _ in 0..20 {
        let (l, _) = render(&mut e, 2_400);
        assert!((sine_hz(&l) / 440.0 - 1.0).abs() < 1.0e-3);
    }
}

#[test]
fn the_gliding_pitch_ends_where_the_steps_are() {
    let play = |change: &dyn Fn(&mut Patch)| {
        let mut p = patch();
        change(&mut p);
        let mut engine = Engine::new(factory_library(), RATE, p);
        engine.note_on(60, 1.0);
        let (mut l, mut r) = (vec![0.0; 4_800], vec![0.0; 4_800]);
        engine.process(&mut l, &mut r);
        l
    };
    let steps = play(&|p| (p.oscillators[0].octave, p.oscillators[0].semitones) = (1, 3));
    let glided = play(&|p| p.oscillators[0].pitch = 15.0);
    assert!(steps
        .iter()
        .zip(&glided)
        .all(|(a, b)| (a - b).abs() < 1.0e-3));
}

#[test]
fn a_warp_without_amount_sounds_like_no_warp() {
    let play = |mode: usize| {
        let mut e = engine(warped(mode, 0.0));
        e.note_on(50, 1.0);
        render(&mut e, 9_600);
        spectrum(&render(&mut e, 1 << 14).0)
    };
    let plain = play(0);
    let loudest = plain.iter().fold(0.0_f32, |p, b| p.max(*b));
    let audible = (18_000.0 / RATE * (1 << 14) as f32) as usize;
    for (mode, name) in WARP_MODES.iter().enumerate().skip(1) {
        let worst = plain
            .iter()
            .zip(play(mode))
            .take(audible)
            .fold(0.0_f32, |p, (a, b)| p.max((a - b).abs()));
        assert!(worst < 0.01 * loudest, "{name}: {}", worst / loudest);
    }
}

#[test]
fn fm_needs_only_the_wave_of_the_other_oscillator_not_its_sound() {
    let play = |amount: f32, on: bool| {
        let mut p = warped(7, amount);
        p.oscillators[1].enabled = on;
        p.oscillators[1].level = 0.0;
        let mut e = engine(p);
        e.note_on(50, 1.0);
        render(&mut e, 4_800).0
    };
    assert_ne!(play(0.0, false), play(0.5, false));
    assert_eq!(play(0.5, true), play(0.5, false));
}

/// Only the sub oscillator or only the noise.
fn without_oscillators() -> Patch {
    let mut p = patch();
    p.oscillators[0].enabled = false;
    p
}

#[test]
fn the_sub_oscillator_plays_its_shapes_in_its_octave() {
    for (shape, name) in SUB_SHAPES.iter().enumerate() {
        let mut p = without_oscillators();
        p.sub.enabled = true;
        p.sub.shape = shape;
        p.sub.octave = -1;
        let mut e = engine(p);
        e.note_on(69, 1.0);
        let sub = render(&mut e, 4_800);

        let mut p = patch();
        p.oscillators[0].position = shape as f32 / 3.0;
        let mut e = engine(p);
        e.note_on(57, 1.0);
        assert!(peak(&sub.0) > 0.1);
        let worst = sub
            .0
            .iter()
            .zip(render(&mut e, 4_800).0)
            .fold(0.0_f32, |p, (a, b)| p.max((a - b).abs()));
        assert!(worst < 1.0e-3, "{name}: {worst}");
    }
}

#[test]
fn noise_follows_the_envelope_and_differs_between_sides_and_notes() {
    let mut p = without_oscillators();
    p.noise.enabled = true;
    for kind in 0..NOISE_KINDS.len() {
        p.noise.kind = kind;
        let mut e = engine(p);
        e.note_on(60, 1.0);
        let (l, r) = render(&mut e, 4_800);
        assert!(peak(&l) > 0.1 && l != r);
        e.note_off(60);
        render(&mut e, 9_600);
        assert_eq!(peak(&render(&mut e, 1_000).0), 0.0);
        e.note_on(60, 1.0);
        assert_ne!(render(&mut e, 4_800).0, l);
    }
}

#[test]
fn switching_the_noise_off_silences_it() {
    let mut p = without_oscillators();
    p.noise.enabled = true;
    let mut e = engine(p);
    e.note_on(60, 1.0);
    assert!(peak(&render(&mut e, 4_800).0) > 0.1);
    p.noise.enabled = false;
    e.set_patch(p);
    render(&mut e, 9_600);
    assert_eq!(peak(&render(&mut e, 1_000).0), 0.0);
}

#[test]
fn stealing_a_voice_does_not_click() {
    let mut e = engine(smooth_patch());
    for note in 30..46 {
        e.note_on(note, 0.8);
    }
    let normal = largest_step(&render(&mut e, 9_600).0);
    let mut out = render(&mut e, 1_003).0;
    e.note_on(46, 0.8);
    out.extend(render(&mut e, 4_800).0);
    assert!(largest_step(&out) < normal * 1.5);
}

/// A table with one cycle of these harmonics.
fn own(spectrum: &[(f32, f32)]) -> Option<Arc<Wavetable>> {
    let cycle = cycle_of(spectrum, 2048);
    Some(Arc::new(Wavetable::from_cycles_as_loud("own", &[cycle])))
}

fn with_own_table(mut p: Patch) -> Patch {
    p.oscillators[0].own_table = true;
    p
}

#[test]
fn an_own_table_replaces_the_built_in_one_only_when_there_is_one() {
    let play = |p: Patch, table: Option<Arc<Wavetable>>| {
        let mut e = engine(p);
        assert!(e.set_own_tables(&[table, None, None]));
        e.note_on(57, 1.0);
        render(&mut e, 4_800).0
    };
    let built_in = play(patch(), None);
    let sine = own(&[(1.0, 0.0)]);
    assert_eq!(play(with_own_table(patch()), None), built_in);
    assert_eq!(play(patch(), sine.clone()), built_in);
    let mut sine_patch = with_own_table(patch());
    sine_patch.oscillators[0].table = 99;
    let heard = play(sine_patch, sine);
    let wanted = play(smooth_patch(), None);
    let error = heard.iter().zip(&wanted).map(|(a, b)| (a - b).abs());
    assert!(error.fold(0.0, f32::max) < 1.0e-3);
}

#[test]
fn an_own_table_full_of_harmonics_has_no_audible_aliasing() {
    // As loud at the top as at the bottom, like an endlessly narrow pulse. The false tones
    // come from reading between samples and lie 44 dB below their equally loud neighbours.
    let spectrum: Vec<_> = (0..1023)
        .map(|i| (0.01 * (i as f32).cos(), 0.01 * (i as f32 * i as f32).sin()))
        .collect();
    let table = own(&spectrum);
    for note in (21..=127).step_by(5) {
        let db = worst_alias(with_own_table(patch()), &table, note);
        assert!(db < -42.0, "note {note}: alias at {db:.1} dB");
    }
}

#[test]
fn exchanging_own_tables_while_a_note_plays_does_not_click() {
    let (a, b) = (own(&[(1.0, 0.0)]), own(&[(-0.6, 0.3)]));
    for warp in [WarpMode::Off, WarpMode::BendIn, WarpMode::Fm] {
        assert_no_click(&format!("own table, {warp:?}"), |e| {
            let mut p = with_own_table(smooth_patch());
            p.oscillators[0].warp = warp;
            p.oscillators[0].warp_amount = 0.2;
            e.set_patch(p);
            assert!(e.set_own_tables(&[a.clone(), a.clone(), None]));
        });
        let mut e = engine(with_own_table(smooth_patch()));
        e.set_own_tables(&[a.clone(), None, None]);
        e.note_on(45, 1.0);
        let normal = largest_step(&render(&mut e, 4_800).0);
        for table in [&b, &a, &None, &b] {
            assert!(e.set_own_tables(&[table.clone(), None, None]));
            let step = largest_step(&render(&mut e, 1_003).0);
            assert!(step < normal * 1.5, "step {step}, normal {normal}");
        }
    }
}

#[test]
fn a_table_that_notes_still_read_is_not_taken_away() {
    let (a, b) = (own(&[(1.0, 0.0)]), own(&[(0.0, 1.0)]));
    let mut e = engine(with_own_table(smooth_patch()));
    e.note_on(45, 1.0);
    render(&mut e, 100);
    assert!(e.set_own_tables(&[a.clone(), None, None]));
    assert!(
        !e.set_own_tables(&[b.clone(), None, None]),
        "notes have to leave first"
    );
    render(&mut e, 1);
    assert!(e.set_own_tables(&[b.clone(), None, None]));
}

#[test]
fn a_missing_table_is_silent_instead_of_crashing() {
    let mut p = patch();
    p.oscillators[0].table = 99;
    let mut e = engine(p);
    e.note_on(60, 1.0);
    assert_eq!(peak(&render(&mut e, 1_000).0), 0.0);
}

#[test]
fn stopping_the_self_test_ends_the_sound() {
    let mut e = engine(patch());
    e.start_self_test();
    assert!(peak(&render(&mut e, 4_800).0) > 0.05);
    assert!(e.self_test_is_running());
    e.stop_self_test();
    assert!(!e.self_test_is_running());
    render(&mut e, 9_600);
    assert_eq!(peak(&render(&mut e, 1_000).0), 0.0);
}

#[test]
fn the_self_test_ends_by_itself() {
    let mut e = engine(patch());
    e.start_self_test();
    render(&mut e, (SELF_TEST_SECONDS * RATE) as usize);
    assert!(!e.self_test_is_running());
    assert_eq!(e.active_voices(), 0);
}

/// Pitch of the only sound in Hz, for sines.
fn heard_hz(e: &mut Engine) -> f32 {
    render(e, 9_600);
    let (l, _) = render(e, RATE as usize);
    l.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f32
}

#[test]
fn pitch_bend_moves_every_source_by_the_range() {
    /// Name of a source and how to hear only it.
    type Choice = (&'static str, fn(&mut Patch));
    let choices: [Choice; 3] = [
        ("A", |_| {}),
        ("B", |p| {
            p.oscillators[0].enabled = false;
            p.oscillators[1].enabled = true;
        }),
        ("sub", |p| {
            p.oscillators[0].enabled = false;
            p.sub.enabled = true;
        }),
    ];
    for (name, change) in choices {
        for (bend, semitones) in [(1.0, 2), (-1.0, -2), (9.0, 2), (0.0, 0), (f32::NAN, 0)] {
            let mut p = smooth_patch();
            change(&mut p);
            let mut e = engine(p);
            e.note_on(69, 1.0);
            render(&mut e, 480);
            e.set_pitch_bend(bend);
            let (heard, wanted) = (heard_hz(&mut e), hz((69 + semitones) as u8));
            assert!((heard - wanted).abs() <= 1.0, "{name} {bend}: {heard} Hz");
        }
    }
}

#[test]
fn bent_notes_have_no_audible_aliasing() {
    for note in [60, 84, 108] {
        for mode in [0, 7] {
            // Bent up by an octave it must sound like the note an octave higher.
            let mut p = warped(mode, 0.5);
            p.bend_range = 12.0;
            let mut e = engine(p);
            e.set_pitch_bend(1.0);
            e.note_on(note, 1.0);
            render(&mut e, 4_800);
            let bent = spectrum(&render(&mut e, 1 << 14).0);
            let mut e = engine(p);
            e.note_on(note + 12, 1.0);
            render(&mut e, 4_800);
            let played = spectrum(&render(&mut e, 1 << 14).0);
            let loudest = peak(&played);
            for (a, b) in bent.iter().zip(&played) {
                assert!((a - b).abs() < 1.0e-3 * loudest, "note {note}, mode {mode}");
            }
        }
    }
}

#[test]
fn bend_and_wheel_do_not_click() {
    assert_no_click("bend", |e| e.set_pitch_bend(1.0));
    assert_no_click("wheel", |e| e.set_mod_wheel(1.0));
    // Dense controller data cuts the sound into tiny blocks.
    let mut e = engine(smooth_patch());
    e.note_on(45, 1.0);
    let normal = largest_step(&render(&mut e, 4_800).0);
    let mut out = Vec::new();
    for i in 0..4_800 {
        e.set_pitch_bend((i as f32 * 0.002).sin());
        out.extend(render(&mut e, 1).0);
    }
    assert!(largest_step(&out) < normal * 1.5);
}

/// True if the notes still sound after the time a release takes.
fn still_sounds(e: &mut Engine) -> bool {
    render(e, 24_000);
    e.active_voices() > 0
}

#[test]
fn the_pedal_holds_released_notes_until_it_comes_up() {
    let mut e = engine(patch());
    e.note_on(60, 1.0);
    e.set_sustain(true);
    e.note_off(60);
    assert!(still_sounds(&mut e));
    e.set_sustain(false);
    assert!(!still_sounds(&mut e));

    // A key that is still down is not released by the pedal.
    e.note_on(60, 1.0);
    e.set_sustain(true);
    e.set_sustain(false);
    assert!(still_sounds(&mut e));
    e.note_off(60);
    assert!(!still_sounds(&mut e));
}

#[test]
fn a_note_played_again_under_the_pedal_belongs_to_its_key() {
    let mut e = engine(patch());
    e.set_sustain(true);
    e.note_on(60, 1.0);
    e.note_off(60);
    e.note_on(60, 1.0);
    assert_eq!(e.active_voices(), 1);
    e.set_sustain(false);
    assert!(still_sounds(&mut e));
}

#[test]
fn notes_held_by_the_pedal_are_taken_over_before_held_keys() {
    let mut e = engine(patch());
    e.note_on(30, 1.0);
    e.set_sustain(true);
    e.note_on(31, 1.0);
    e.note_off(31);
    for note in 40..40 + MAX_VOICES as u8 - 1 {
        e.note_on(note, 1.0);
    }
    e.set_sustain(false);
    render(&mut e, 24_000);
    // The pedal note had to go, the older key stayed.
    assert_eq!(e.active_voices(), MAX_VOICES);
}

#[test]
fn nothing_hangs_on_the_pedal_after_release_all_and_the_self_test() {
    let mut e = engine(patch());
    e.set_sustain(true);
    e.note_on(60, 1.0);
    e.release_all();
    assert!(!still_sounds(&mut e));
    e.note_on(60, 1.0);
    e.note_off(60);
    assert!(!still_sounds(&mut e), "the pedal is up again");

    e.set_sustain(true);
    e.start_self_test();
    render(&mut e, 24_000);
    e.stop_self_test();
    assert!(!still_sounds(&mut e));
}

fn filtered(kind: &str, cutoff_hz: f32, resonance: f32) -> Patch {
    let mut p = patch();
    p.filters[0].enabled = true;
    p.filters[0].kind = FILTER_TYPES.iter().position(|k| *k == kind).unwrap();
    p.filters[0].cutoff_hz = cutoff_hz;
    p.filters[0].resonance = resonance;
    p
}

/// Loudness of a single tone after the filter against the tone without it.
fn measured_gain(mut p: Patch, note: u8) -> f32 {
    p.oscillators[0].position = 0.0; // sine
    let level = |p: Patch| {
        let mut e = engine(p);
        e.note_on(note, 1.0);
        render(&mut e, 24_000);
        let (l, _) = render(&mut e, 24_000);
        (l.iter().map(|s| s * s).sum::<f32>() / l.len() as f32).sqrt()
    };
    let with = level(p);
    p.filters.iter_mut().for_each(|f| f.enabled = false);
    with / level(p)
}

#[test]
fn every_filter_type_has_the_calculated_curve() {
    let db = |gain: f32| 20.0 * gain.max(1.0e-4).log10();
    for kind in FILTER_TYPES {
        for (cutoff, resonance) in [(300.0, 0.0), (1_000.0, 0.5), (4_000.0, 1.0)] {
            let mut p = filtered(kind, cutoff, resonance);
            // The start, the middle and the end.
            p.filters[0].morph = resonance;
            if kind.starts_with("Dirty") {
                p.oscillators[0].level = 0.004;
            }
            for note in (24..=128).step_by(8).filter(|n| *n < 128) {
                let measured = db(measured_gain(p, note));
                let wanted = db(filter_gain(&p.filters[0], hz(note), RATE));
                // Very quiet tones drown in the rounding of the test itself.
                if wanted > -70.0 {
                    let error = (measured - wanted).abs();
                    let what = format!("{kind}, {cutoff} Hz, resonance {resonance}, note {note}");
                    assert!(error < 0.3, "{what}: {measured} dB, not {wanted} dB");
                }
            }
        }
    }
}

#[test]
fn slopes_and_cutoff_are_as_named() {
    let db = |kind: &str, hz: f32| {
        let p = filtered(kind, 1_000.0, 0.0);
        20.0 * filter_gain(&p.filters[0], hz, RATE).log10()
    };
    for (kind, slope) in [("Low 12", 12.0), ("Low 24", 24.0)] {
        assert!((db(kind, 1_000.0) + 3.0).abs() < 0.1, "{kind}");
        assert!((db(kind, 2_000.0) - db(kind, 4_000.0) - slope).abs() < 1.0);
        assert!(db(kind, 50.0).abs() < 0.1);
    }
    for (kind, slope) in [("High 12", 12.0), ("High 24", 24.0)] {
        assert!((db(kind, 250.0) - db(kind, 125.0) - slope).abs() < 1.0);
        assert!(db(kind, 15_000.0).abs() < 0.1);
    }
    for kind in ["Band 12", "Band 24"] {
        assert!(db(kind, 1_000.0).abs() < 0.1);
    }
    for kind in ["Notch 12", "Notch 24"] {
        assert!(db(kind, 1_000.0) < -60.0);
    }
}

#[test]
fn morph_goes_from_low_over_band_or_notch_to_high_and_moves_the_second_cutoff() {
    let db = |kind: &str, morph: f32, hz: f32| {
        let mut p = filtered(kind, 1_000.0, 0.0);
        p.filters[0].morph = morph;
        20.0 * filter_gain(&p.filters[0], hz, RATE).log10()
    };
    for slope in [12, 24] {
        for (morph, plain) in [(0.0, "Low"), (0.5, "Band"), (1.0, "High")] {
            for hz in [100.0, 1_000.0, 6_000.0] {
                let wanted = db(&format!("{plain} {slope}"), 0.0, hz);
                let found = db(&format!("Morph Band {slope}"), morph, hz);
                // The two stages differ, those of the plain band do not: 3 dB beside the top.
                let most = if (plain, slope) == ("Band", 24) {
                    3.1
                } else {
                    0.1
                };
                assert!(
                    (found - wanted).abs() < most,
                    "{plain} {slope} {hz}: {found}"
                );
            }
        }
        let notch = format!("Morph Notch {slope}");
        assert!(db(&notch, 0.5, 1_000.0) < -60.0 && db(&notch, 0.5, 50.0) > -0.5);
        assert!(db(&notch, 0.0, 50.0) > -0.5 && db(&notch, 1.0, 50.0) < -20.0);
    }
    assert!(db("Two Notches", 0.4, 1_000.0) < -60.0);
    assert!(db("Two Notches", 0.4, 4_000.0) < -30.0);
    assert!(db("Two Notches", 0.0, 4_000.0) > -3.0);
    assert!(db("Wide Band", 0.6, 4_000.0) > -1.0 && db("Wide Band", 0.0, 8_000.0) < -20.0);
}

#[test]
fn a_ring_modulator_makes_sum_and_difference() {
    let mut p = filtered("Ring Mod", 1_000.0, 0.0);
    p.oscillators[0].position = 0.0; // sine
    let mut e = engine(p);
    e.note_on(81, 1.0); // 880 Hz
    render(&mut e, 4_800);
    let (l, _) = render(&mut e, 48_000);
    let tone = |hz: f32| {
        let turn = |i: usize| std::f32::consts::TAU * (hz * i as f32 / RATE).fract();
        let sum = |f: fn(f32) -> f32| l.iter().enumerate().map(|(i, s)| s * f(turn(i))).sum();
        let (a, b): (f32, f32) = (sum(f32::sin), sum(f32::cos));
        a.hypot(b)
    };
    let (difference, sum, plain) = (tone(120.0), tone(1_880.0), tone(880.0));
    assert!((difference / sum - 1.0).abs() < 0.05, "{difference} {sum}");
    assert!(plain < 0.01 * sum, "{plain} {sum}");
}

#[test]
fn distorted_filters_have_no_audible_aliasing() {
    for kind in ["Dirty 12", "Dirty 24"] {
        for (note, resonance) in [(45, 0.6), (81, 0.6), (93, 0.3)] {
            let p = filtered(kind, 3_000.0, resonance);
            let db = worst_alias_db(p, note);
            assert!(db < -60.0, "{kind}, note {note}: alias at {db:.1} dB");
        }
    }
}

#[test]
fn the_cutoff_follows_the_keys() {
    let mut p = filtered("Low 24", 1_000.0, 0.0);
    p.filters[0].key_tracking = 1.0;
    let low = measured_gain(p, 60 + 12);
    let high = measured_gain(p, 60 + 36);
    assert!((low / high - 1.0).abs() < 0.02, "{low} {high}");
    p.filters[0].key_tracking = 0.0;
    assert!(measured_gain(p, 60 + 36) < 0.5 * high);
}

#[test]
fn filters_work_in_series_and_side_by_side() {
    // In dB.
    let gain = |p: Patch, note: u8| 20.0 * measured_gain(p, note).log10();
    let one = filtered("Low 12", 600.0, 0.3);
    let mut two = one;
    two.filters[1] = one.filters[0];
    for note in [57, 81, 93] {
        let single = gain(one, note);
        assert!((gain(two, note) - single).abs() < 0.1, "equal ones share");
        let mut series = two;
        series.filters_in_series = true;
        assert!((gain(series, note) - 2.0 * single).abs() < 0.3);
        // Only the second one is on: the source goes straight into it.
        series.filters[0].enabled = false;
        assert!((gain(series, note) - single).abs() < 0.1);
        // The source goes only into the first one and still reaches the second one.
        series.filters[0].enabled = true;
        series.filters[1].sources = [false; 5];
        assert!((gain(series, note) - 2.0 * single).abs() < 0.3);
        series.filters_in_series = false;
        assert!((gain(series, note) - single).abs() < 0.1);
    }
}

#[test]
fn oscillator_c_plays_like_the_others() {
    let [a, off, _] = patch().oscillators;
    let sound = |oscillators, sources| {
        let mut p = filtered("Low 24", 500.0, 0.2);
        p.oscillators = oscillators;
        p.filters[0].sources = sources;
        let mut e = engine(p);
        e.note_on(50, 0.7);
        render(&mut e, 4_800).0
    };
    let [with_a, with_c] = [
        ([a, off, off], [true, false, false, false, false]),
        ([off, off, a], [false, false, false, false, true]),
    ]
    .map(|(oscillators, sources)| sound(oscillators, sources));
    assert!(peak(&with_a) > 0.05);
    assert_eq!(with_a, with_c);
    // A modulates it.
    let fm = OscillatorSettings {
        warp: WarpMode::Fm,
        warp_amount: 0.5,
        ..a
    };
    assert_ne!(
        sound([off, off, fm], [false; 5]),
        sound([off, off, a], [false; 5])
    );
}

#[test]
fn fast_sweeps_at_full_resonance_stay_stable() {
    for kind in FILTER_TYPES {
        let mut p = filtered(kind, 20.0, 1.0);
        p.filters[0].drive = 1.0;
        p.filters[0].key_tracking = 1.0;
        let mut e = engine(p);
        for note in [12, 60, 127] {
            e.note_on(note, 1.0);
        }
        let mut worst = 0.0_f32;
        for i in 0..3_000 {
            p.filters[0].cutoff_hz = if i % 2 == 0 { 20.0 } else { 20_000.0 };
            p.filters[0].morph = (i % 3) as f32 / 2.0;
            e.set_patch(p);
            let (l, _) = render(&mut e, 1 + i % 90);
            assert!(l.iter().all(|s| s.is_finite()));
            worst = worst.max(peak(&l));
        }
        assert!(worst < 12.0, "{kind}: {worst}");
        // Nothing keeps ringing.
        e.release_all();
        render(&mut e, 9_600);
        assert_eq!(peak(&render(&mut e, 1_000).0), 0.0);
    }
}

#[test]
fn only_chosen_sources_go_through_the_filter() {
    let mut p = filtered("Low 24", 100.0, 0.0);
    let sound = |p: Patch| {
        let mut e = engine(p);
        e.note_on(84, 1.0);
        render(&mut e, 4_800).0
    };
    let filtered = peak(&sound(p));
    p.filters[0].sources[0] = false;
    let past = sound(p);
    assert!(filtered < 0.05 * peak(&past), "{filtered}");
    p.filters[0].enabled = false;
    assert_eq!(sound(p), past, "a filter without sources changes nothing");
    p.filters[0].enabled = true;
    p.oscillators[0].enabled = false;
    p.sub.enabled = true;
    p.sub.shape = 2;
    let through = peak(&sound(p));
    p.filters[0].sources[2] = false;
    assert!(through < 0.05 * peak(&sound(p)));
    p.sub.enabled = false;
    p.noise.enabled = true;
    let through = peak(&sound(p));
    p.filters[0].sources[3] = false;
    assert!(through < 0.3 * peak(&sound(p)));
}

#[test]
fn the_filter_does_not_click_when_it_changes() {
    type Change = (&'static str, fn(&mut Patch, usize));
    let changes: [Change; 9] = [
        ("second filter", |p, i| p.filters[1].enabled = i % 2 == 0),
        ("in series", |p, i| {
            p.filters[1].enabled = true;
            p.filters_in_series = i % 2 == 0;
        }),
        ("source of the second filter", |p, i| {
            p.filters[1].enabled = true;
            p.filters[1].sources[0] = i % 2 == 0;
        }),
        ("cutoff", |p, i| {
            p.filters[0].cutoff_hz = [300.0, 3_000.0][i % 2]
        }),
        ("resonance", |p, i| p.filters[0].resonance = (i % 2) as f32),
        ("type", |p, i| {
            p.filters[0].kind = i * 3 % FILTER_TYPES.len()
        }),
        ("drive", |p, i| p.filters[0].drive = (i % 2) as f32),
        ("on and off", |p, i| p.filters[0].enabled = i % 2 == 0),
        ("source", |p, i| p.filters[0].sources[0] = i % 2 == 0),
    ];
    for (name, change) in changes {
        let mut p = filtered("Low 24", 800.0, 0.3);
        p.oscillators[0].position = 0.0;
        let mut e = engine(p);
        e.note_on(45, 1.0);
        render(&mut e, 4_800);
        let mut out = Vec::new();
        for i in 0..32 {
            change(&mut p, i);
            e.set_patch(p);
            out.extend(render(&mut e, 1_501).0);
        }
        // Loudest treble that a click would have, against the tone.
        let bins = spectrum(&out);
        let first = (6_000.0 / RATE * 2.0 * bins.len() as f32) as usize;
        let tone = peak(&bins);
        let treble = 20.0 * (peak(&bins[first..]) / tone).log10();
        println!("{name}: {treble:.1} dB");
        assert!(treble < -95.0, "{name}: {treble} dB");
    }
}

#[test]
fn the_drive_has_little_aliasing() {
    for (note, limit) in [
        (48, -65.0),
        (72, -55.0),
        (84, -50.0),
        (96, -45.0),
        (108, -40.0),
    ] {
        for position in [0.0, 2.0 / 3.0] {
            let mut p = filtered("Low 12", 20_000.0, 0.0);
            p.oscillators[0].position = position;
            p.filters[0].drive = 1.0;
            let worst = worst_alias_db(p, note);
            println!("note {note}, position {position}: {worst:.1} dB");
            assert!(
                worst < limit,
                "note {note}, position {position}: {worst} dB"
            );
        }
    }
}

#[test]
fn the_filter_and_fm_do_not_delay_the_sound() {
    // A tone that comes late starts when its envelope is already open: a step.
    let start = |mut p: Patch| {
        p.oscillators[0].position = 0.0;
        p.oscillators[0].unison = 2;
        p.amp_envelope.attack = 0.001;
        let mut e = engine(p);
        e.note_on(48, 1.0);
        largest_step(&render(&mut e, 200).0)
    };
    let mut p = filtered("Low 12", 20_000.0, 0.0);
    let with = start(p);
    p.filters[0].enabled = false;
    let without = start(p);
    assert!(with < without + 0.015, "{with}, without {without}");
    p.oscillators[0].warp = WarpMode::Fm;
    let fm = start(p);
    assert!(fm < without + 0.015, "{fm}, without {without}");
}

#[test]
fn filtered_and_unfiltered_sources_stay_together() {
    let mut p = filtered("Low 12", 20_000.0, 0.0);
    p.oscillators[0].position = 0.0;
    p.oscillators[1] = p.oscillators[0];
    let level = |p: Patch| {
        let mut e = engine(p);
        e.note_on(96, 1.0);
        render(&mut e, 4_800);
        peak(&render(&mut e, 4_800).0)
    };
    p.filters[0].sources = [true, false, false, false, false];
    let one = level(p);
    p.filters[0].sources = [false; 5];
    let both_past = level(p);
    assert!(one > 0.9 * both_past, "{one}, not {both_past}");
}

#[test]
fn the_arpeggiator_takes_and_gives_back_the_keys() {
    let arp = |enabled| ArpSettings {
        enabled,
        beats: 1.0,
        gate: 0.5,
        ..ArpSettings::default()
    };
    let mut e = engine(patch());
    e.note_on(60, 1.0);
    e.note_on(64, 1.0);
    render(&mut e, 480);
    assert_eq!(e.active_voices(), 2);
    e.set_arpeggiator(arp(true));
    let steps: Vec<_> = (0..8)
        .map(|_| {
            render(&mut e, 24_000);
            e.arpeggiator_step()
        })
        .collect();
    assert_eq!(steps, (0..8).map(Some).collect::<Vec<_>>());
    // In the second half of a step nothing sounds.
    render(&mut e, 23_900);
    assert_eq!(e.active_voices(), 0);
    e.set_arpeggiator(arp(false));
    render(&mut e, 9_600);
    assert_eq!(e.active_voices(), 2, "the fingers are still down");
    e.note_off(60);
    e.note_off(64);
    render(&mut e, 9_600);
    assert_eq!(e.active_voices(), 0);

    // Everything that asks for silence stops it, also with "hold".
    e.set_arpeggiator(ArpSettings {
        hold: true,
        ..arp(true)
    });
    for stop in [Engine::release_all, Engine::reset] {
        e.note_on(60, 1.0);
        e.note_off(60);
        render(&mut e, 30_000);
        assert_eq!(e.active_voices(), 1);
        stop(&mut e);
        render(&mut e, 9_600);
        assert_eq!(e.active_voices(), 0);
    }
}

fn arp(enabled: bool, beats: f32) -> ArpSettings {
    ArpSettings {
        enabled,
        beats,
        ..ArpSettings::default()
    }
}

#[test]
fn nothing_hangs_when_the_arpeggiator_takes_over_many_keys() {
    for pedal in [false, true] {
        let mut e = engine(smooth_patch());
        let off = ArpSettings {
            hold: true,
            ..arp(false, 0.25)
        };
        e.set_arpeggiator(off);
        e.set_sustain(pedal);
        e.note_on(36, 1.0);
        for note in 60..76 {
            e.note_on(note, 0.5);
            e.note_off(note);
        }
        render(&mut e, 480);
        e.set_arpeggiator(ArpSettings {
            enabled: true,
            ..off
        });
        e.note_off(36);
        e.set_sustain(false);
        e.set_arpeggiator(arp(true, 0.25));
        render(&mut e, 96_000);
        assert_eq!(e.active_voices(), 0, "pedal {pedal}");
    }
}

#[test]
fn the_arpeggiator_plays_every_time_round_a_short_loop() {
    let mut e = engine(smooth_patch());
    e.set_arpeggiator(arp(true, 1.0));
    e.note_on(60, 1.0);
    // One beat at 120 BPM, again and again.
    for round in 0..4 {
        let mut loudest = 0.0_f32;
        for block in 0..50 {
            e.set_transport(Transport {
                tempo: 120.0,
                beat: Some(f64::from(block) / 50.0),
            });
            loudest = loudest.max(peak(&render(&mut e, 480).0));
        }
        assert!(loudest > 0.05, "round {round}: {loudest}");
    }
}

#[test]
fn changing_to_a_comb_does_not_repeat_an_edge() {
    let mut p = filtered("Low 12", 800.0, 0.7);
    p.oscillators[0].position = 0.0;
    let mut e = engine(p);
    e.note_on(40, 1.0);
    render(&mut e, 9_600);
    p.filters[0].kind = FILTER_TYPES.iter().position(|t| *t == "Comb").unwrap();
    e.set_patch(p);
    let change = largest_step(&render(&mut e, 4_800).0);
    let steady = largest_step(&render(&mut e, 4_800).0);
    assert!(change < 2.0 * steady, "{change} instead of {steady}");
}

#[test]
fn keys_and_the_sequencer_can_hold_the_same_note() {
    use soundify_dsp::{ArpSettings, Clip, ClipNote, ClipSettings};
    let mut e = engine(patch());
    let one = ClipNote {
        start: 0.0,
        length: 1.0,
        note: 60,
        velocity: 1.0,
        chance: 1.0,
    };
    e.set_clip(&Some(std::sync::Arc::new(Clip::new(vec![one], 4))));
    let runs = |running| ClipSettings {
        enabled: true,
        by_itself: true,
        running,
        ..ClipSettings::default()
    };
    // At 120 per minute the pattern holds its note for half a second.
    let play = |e: &mut Engine, seconds: f32| {
        let mut out = [vec![0.0; (seconds * 48_000.0) as usize], vec![]];
        out[1] = out[0].clone();
        let [l, r] = &mut out;
        e.process(l, r);
        e.active_voices()
    };
    e.set_sequencer(runs(true));
    e.note_on(60, 1.0);
    assert_eq!(play(&mut e, 1.8), 1, "the finger is still there");
    e.note_off(60);
    assert_eq!(play(&mut e, 0.1), 0);
    // The next round begins at 2 s: a finger that comes and goes does not end it.
    play(&mut e, 0.15);
    e.note_on(60, 1.0);
    e.note_off(60);
    assert_eq!(play(&mut e, 0.4), 1);
    // Stopped, nothing goes on, also with the arpeggiator holding keys.
    e.set_arpeggiator(ArpSettings {
        enabled: true,
        hold: true,
        ..ArpSettings::default()
    });
    play(&mut e, 2.0);
    assert!(e.arpeggiator_step().is_some());
    e.set_sequencer(runs(false));
    play(&mut e, 5.0);
    assert_eq!((e.arpeggiator_step(), e.active_voices()), (None, 0));
}

#[test]
fn a_velocity_that_is_no_number_spoils_nothing() {
    for nonsense in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut e = engine(patch());
        e.note_on(60, 0.8);
        render(&mut e, 1000);
        // The same key again, while it still sounds.
        e.note_on(60, nonsense);
        let (l, r) = render(&mut e, 5000);
        assert!(l.iter().chain(&r).all(|s| s.is_finite()), "{nonsense}");
        e.note_off(60);
        render(&mut e, 20_000);
        e.note_on(64, 0.8);
        let (l, _) = render(&mut e, 5000);
        assert!(l.iter().all(|s| s.is_finite()) && peak(&l) > 0.05);
    }
}
