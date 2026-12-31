//! Recordings and grains, measured on the output of the engine.

use std::sync::Arc;

use realfft::RealFftPlanner;
use soundify_dsp::*;

const RATE: f32 = 48_000.0;
const SAMPLE: usize = 1;
const GRAINS: usize = 2;
const SPECTRAL: usize = 3;

fn hz(note: u8) -> f32 {
    440.0 * ((f32::from(note) - 69.0) / 12.0).exp2()
}

/// A recording of the middle C with harmonics up to `highest` Hz.
fn recording(seconds: f32, highest: f32) -> Arc<Sample> {
    let sound: Vec<[f32; 2]> = (0..(seconds * RATE) as usize)
        .map(|i| {
            let phase = f64::from(hz(60)) / f64::from(RATE) * i as f64;
            let harmonics = (highest / hz(60)) as usize;
            let sum: f64 = (1..=harmonics)
                .map(|k| (std::f64::consts::TAU * (phase * k as f64).fract()).sin() / k as f64)
                .sum();
            [0.4 * sum as f32; 2]
        })
        .collect();
    Arc::new(Sample::new(&sound, RATE))
}

/// An engine that plays only a recording, and the settings to change it.
fn engine(sample: &Arc<Sample>, kind: usize, change: impl Fn(&mut Patch)) -> (Engine, Patch) {
    let oscillator = OscillatorSettings {
        enabled: false,
        table: 0,
        own_table: false,
        position: 0.0,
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
        kind,
        sample: SampleSettings::default(),
    };
    let mut patch = Patch {
        oscillators: [oscillator; OSCILLATOR_COUNT],
        sub: SubSettings {
            enabled: false,
            shape: 0,
            octave: 0,
            level: 0.0,
        },
        noise: NoiseSettings {
            enabled: false,
            kind: 0,
            level: 0.0,
        },
        filters: Default::default(),
        filters_in_series: false,
        amp_envelope: EnvelopeSettings {
            attack: 0.0,
            decay: 0.0,
            sustain: 1.0,
            release: 0.01,
            ..Default::default()
        },
        effects: EffectSettings::default(),
        side_chains: Default::default(),
        split: SplitSettings::default(),
        outputs: [0; OUTPUTS],
        master_gain: 1.0,
        bend_range: 2.0,
        voicing: Default::default(),
    };
    patch.oscillators[0].enabled = true;
    change(&mut patch);
    let mut engine = Engine::new(factory_library(), RATE, patch);
    assert!(engine.set_own_samples(&[Some(sample.clone()), None, None]));
    (engine, patch)
}

fn render(engine: &mut Engine, seconds: f32) -> Vec<f32> {
    let mut left = vec![0.0; (seconds * RATE) as usize];
    let mut right = left.clone();
    engine.process(&mut left, &mut right);
    left
}

fn peak(s: &[f32]) -> f32 {
    s.iter().fold(0.0, |p, s| p.max(s.abs()))
}

fn largest_step(s: &[f32]) -> f32 {
    s.windows(2).fold(0.0, |p, w| p.max((w[1] - w[0]).abs()))
}

/// Magnitudes with a Blackman-Harris window.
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

fn loudest_hz(samples: &[f32]) -> f32 {
    let bins = spectrum(samples);
    let (i, _) = bins
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap();
    i as f32 * RATE / samples.len() as f32
}

#[test]
fn keys_play_a_recording_at_their_pitch() {
    let sample = recording(3.0, 300.0);
    for kind in [SAMPLE, GRAINS] {
        for note in [48, 60, 72, 79] {
            let (mut e, _) = engine(&sample, kind, |p| {
                p.oscillators[0].sample.grain_seconds = 0.5;
            });
            e.note_on(note, 1.0);
            let heard = loudest_hz(&render(&mut e, 0.7)[4_000..]);
            assert!(
                (heard / hz(note) - 1.0).abs() < 0.03,
                "{kind} {note}: {heard}"
            );
        }
    }
    // Another key for the recording.
    let (mut e, _) = engine(&sample, SAMPLE, |p| p.oscillators[0].sample.root = 72.0);
    e.note_on(72, 1.0);
    let heard = loudest_hz(&render(&mut e, 0.7));
    assert!((heard / hz(60) - 1.0).abs() < 0.02, "{heard}");
}

#[test]
fn no_key_has_audible_aliasing() {
    let sample = recording(20.0, 23_000.0);
    for note in [36, 55, 60, 67, 78, 91, 103, 120] {
        let (mut e, _) = engine(&sample, SAMPLE, |_| {});
        e.note_on(note, 1.0);
        render(&mut e, 0.02);
        // Short enough for the highest key to stay inside the recording.
        let sound = render(&mut e, 0.5);
        let bins = spectrum(&sound);
        let per_bin = RATE / sound.len() as f32;
        let loudest = bins.iter().fold(0.0_f32, |p, b| p.max(*b));
        let worst = bins
            .iter()
            .enumerate()
            .skip(8)
            .filter(|(i, _)| {
                let f = *i as f32 * per_bin;
                let harmonic = f / hz(note);
                let away = (harmonic - harmonic.round()).abs() * hz(note);
                f < 20_000.0 && away > 6.0 * per_bin
            })
            .fold(0.0_f32, |p, (_, b)| p.max(*b));
        let db = 20.0 * (worst / loudest).log10();
        assert!(db < -65.0, "note {note}: alias at {db:.1} dB");
    }
}

#[test]
fn once_ends_and_loops_go_on_without_clicks() {
    let sample = recording(0.5, 300.0);
    for (mode, name) in LOOP_MODES.iter().enumerate() {
        // Places that fit no cycle.
        let (mut e, _) = engine(&sample, SAMPLE, |p| {
            let s = &mut p.oscillators[0].sample;
            (s.loop_mode, s.start, s.end, s.loop_start) = (mode, 0.1003, 0.8007, 0.3011);
        });
        e.note_on(60, 1.0);
        let sound = render(&mut e, 3.0);
        assert!(peak(&sound[2_000..8_000]) > 0.03, "{name}");
        // The tone itself moves by up to 0.034 of its peak per sample.
        let step = largest_step(&sound[500..]) / peak(&sound);
        assert!(step < 0.06, "{name}: {step}");
        let end = peak(&sound[(2.5 * RATE) as usize..]);
        if matches!(mode, 1 | 2) {
            assert!(end > 0.03, "{name} ended");
        } else {
            assert!(end < 1.0e-4, "{name} goes on");
        }
    }
}

#[test]
fn a_repeated_key_starts_the_recording_again() {
    let sample = recording(0.2, 300.0);
    let (mut e, _) = engine(&sample, SAMPLE, |_| {});
    e.note_on(60, 1.0);
    assert!(peak(&render(&mut e, 0.1)) > 0.03);
    assert!(peak(&render(&mut e, 0.3)[9_600..]) < 1.0e-4);
    e.note_on(60, 1.0);
    assert!(peak(&render(&mut e, 0.1)) > 0.03);
}

#[test]
fn grains_go_on_and_stay_in_level() {
    let sample = recording(1.0, 300.0);
    let whole = {
        let (mut e, _) = engine(&sample, SAMPLE, |p| p.oscillators[0].sample.loop_mode = 1);
        e.note_on(60, 1.0);
        peak(&render(&mut e, 0.5))
    };
    for (seconds, rate) in [(0.02, 100.0), (0.08, 25.0), (0.3, 60.0), (0.005, 200.0)] {
        let (mut e, _) = engine(&sample, GRAINS, |p| {
            let s = &mut p.oscillators[0].sample;
            (s.grain_seconds, s.grain_rate, s.spray, s.scan) = (seconds, rate, 0.1, 1.0);
        });
        e.note_on(60, 1.0);
        let sound = render(&mut e, 4.0);
        let late = peak(&sound[(3.0 * RATE) as usize..]) / whole;
        assert!((0.2..3.0).contains(&late), "{seconds} s, {rate}/s: {late}");
        let step = largest_step(&sound) / peak(&sound);
        assert!(step < 0.06, "{seconds} s, {rate}/s: {step}");
    }
}

#[test]
fn changing_everything_while_a_note_plays_does_not_click() {
    let (first, second) = (recording(1.0, 300.0), recording(0.7, 300.0));
    let (mut e, mut patch) = engine(&first, SAMPLE, |p| {
        p.oscillators[0].sample.loop_mode = 1;
    });
    e.note_on(60, 1.0);
    let mut sound = Vec::new();
    for i in 0..60 {
        let osc = &mut patch.oscillators[0];
        osc.kind = [SAMPLE, GRAINS, SAMPLE, 0][i / 5 % 4];
        osc.position = 0.0;
        osc.sample.start = (i % 7) as f32 / 8.0;
        osc.sample.end = 1.0 - (i % 5) as f32 / 10.0;
        osc.sample.loop_start = (i % 4) as f32 / 5.0;
        osc.unison = 1 + i / 13;
        e.set_patch(patch);
        let newest = if i / 9 % 2 == 0 { &first } else { &second };
        e.set_own_samples(&[Some(newest.clone()), None, None]);
        sound.extend(render(&mut e, 0.03));
    }
    // A fade within one control block is steeper than the tone, but no jump.
    let step = largest_step(&sound) / peak(&sound);
    assert!(step < 0.12, "{step}");
}

#[test]
fn without_a_recording_there_is_silence_and_nonsense_does_no_harm() {
    let sample = recording(0.3, 2_000.0);
    for kind in [SAMPLE, GRAINS, SPECTRAL] {
        let (mut e, _) = engine(&sample, kind, |_| {});
        e.set_own_samples(&[None, None, None]);
        render(&mut e, 0.01);
        while !e.set_own_samples(&[None, None, None]) {
            render(&mut e, 0.01);
        }
        e.note_on(60, 1.0);
        assert_eq!(peak(&render(&mut e, 0.1)), 0.0);
        for odd in [0.0_f32, -1.0e9, 1.0e9] {
            for mode in 0..6 {
                let (mut e, _) = engine(&sample, kind, |p| {
                    p.oscillators[0].unison = 16;
                    p.oscillators[0].sample = SampleSettings {
                        root: odd.clamp(-200.0, 200.0),
                        start: odd,
                        end: odd,
                        loop_mode: mode,
                        loop_start: odd,
                        grain_seconds: odd,
                        grain_rate: odd,
                        spray: odd,
                        scan: odd,
                        scatter: odd.clamp(-24.0, 24.0),
                        stretch: odd,
                        shift: odd,
                        clean: odd,
                        smear: odd,
                    };
                });
                e.note_on(127, 1.0);
                let sound = render(&mut e, 0.1);
                assert!(sound.iter().all(|s| s.is_finite() && s.abs() < 20.0));
            }
        }
    }
}

/// A tone that begins at its peak, `cycles` long.
fn from_the_peak(cycles: f32) -> Arc<Sample> {
    let sound: Vec<[f32; 2]> = (0..(cycles * 480.0) as usize)
        .map(|i| [(i as f32 / 480.0 * std::f32::consts::TAU).cos(); 2])
        .collect();
    Arc::new(Sample::new(&sound, RATE))
}

#[test]
fn a_loop_over_the_whole_recording_does_not_click() {
    // One made for loops, and one that stops anywhere.
    for (cycles, limit) in [(30.0, 0.015), (30.5, 0.03)] {
        let sample = from_the_peak(cycles);
        let (mut e, _) = engine(&sample, SAMPLE, |p| p.oscillators[0].sample.loop_mode = 1);
        e.note_on(60, 1.0);
        let sound = &render(&mut e, 2.0)[960..];
        let step = largest_step(sound) / peak(sound);
        assert!(step < limit, "{cycles} cycles: {step}");
        if cycles == 30.0 {
            for cycle in sound.chunks_exact(480) {
                assert!(peak(cycle) > 0.98 * peak(sound), "it dips");
            }
        }
    }
}
