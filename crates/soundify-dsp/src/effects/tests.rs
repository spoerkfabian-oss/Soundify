//! Behaviour of the effects, measured on their output.

use std::sync::LazyLock;

use realfft::RealFftPlanner;

use super::*;
use crate::room::built_in_room;
use crate::smoothing::block_coefficient;
use crate::CONTROL_BLOCK;

const RATE: f32 = 48_000.0;
const HYPER: usize = 0;
const DISTORTION: usize = 1;
const COMPRESSOR: usize = 6;
const REVERB: usize = 7;
const EQ: usize = 8;
const SHIFTER: usize = 9;
const UTILITY: usize = 10;

fn with(effects: &[usize]) -> EffectSettings {
    let mut s = EffectSettings::default();
    effects.iter().for_each(|e| s.enabled[*e] = true);
    s
}

/// Sends `input` (time in samples to a stereo sample) through a rack. `settings` may change
/// them for every block.
static ROOM: LazyLock<[Option<Arc<Room>>; 2]> = LazyLock::new(|| {
    [0, 8].map(|which| {
        let answer = built_in_room(which, RATE);
        Some(Arc::new(Room::new(&answer, RATE, RATE)))
    })
});

fn rack_with_room(sample_rate: f32) -> Rack {
    let mut rack = Rack::new(sample_rate);
    rack.set_room(&ROOM[0]);
    rack
}

fn run(
    rack: &mut Rack,
    seconds: f32,
    mut settings: impl FnMut(f32) -> EffectSettings,
    input: impl Fn(usize) -> [f32; 2],
) -> [Vec<f32>; 2] {
    let mut out = [vec![], vec![]];
    let blocks = (seconds * RATE) as usize / CONTROL_BLOCK;
    for b in 0..blocks {
        let start = b * CONTROL_BLOCK;
        let mut block = [[0.0; CONTROL_BLOCK]; 2];
        let [left, right] = &mut block;
        for (i, (l, r)) in left.iter_mut().zip(right).enumerate() {
            [*l, *r] = input(start + i);
        }
        let s = settings(start as f32 / RATE);
        let coefficient = block_coefficient(CONTROL_BLOCK, RATE);
        rack.process(&s, &mut block, CONTROL_BLOCK, RATE, 120.0, coefficient);
        for (out, side) in out.iter_mut().zip(&block) {
            out.extend(side);
        }
    }
    out
}

fn tone(hz: f32, level: f32) -> impl Fn(usize) -> [f32; 2] {
    move |i| {
        let x = (f64::from(hz) * i as f64 / f64::from(RATE)).fract();
        [level * (x * std::f64::consts::TAU).sin() as f32; 2]
    }
}

/// Something with many tones that never repeats.
fn noise(level: f32) -> impl Fn(usize) -> [f32; 2] {
    move |i| {
        let mut x = (i as u32 + 1).wrapping_mul(0x9E37_79B9);
        x ^= x >> 15;
        x = x.wrapping_mul(0x85EB_CA6B);
        x ^= x >> 13;
        [level * (x as f32 / u32::MAX as f32 * 2.0 - 1.0); 2]
    }
}

fn loudness(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

fn peak_of(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |p, s| p.max(s.abs()))
}

/// The sharpest corner: a click has one, a sine has not.
fn sharpest(samples: &[f32]) -> f32 {
    let corners = samples.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs());
    corners.fold(0.0, f32::max)
}

fn decibels(ratio: f32) -> f32 {
    20.0 * ratio.max(1.0e-9).log10()
}

#[test]
fn every_effect_is_heard_and_ends_in_silence() {
    for (which, name) in EFFECT_NAMES.iter().enumerate() {
        let mut rack = rack_with_room(RATE);
        let input = noise(0.3);
        let burst = |i: usize| if i < 24_000 { input(i) } else { [0.0; 2] };
        let mut s = with(&[which]);
        s.equalizer.bands[0].gain = 2.0;
        s.utility.gain = 2.0;
        let out = run(&mut rack, 14.0, |_| s, burst);
        let changed = (0..24_000).any(|i| (out[0][i] - input(i)[0]).abs() > 0.01);
        assert!(changed, "{name}");
        let level = decibels(loudness(&out[0][12_000..24_000]) / loudness_of_noise());
        assert!((-12.0..12.0).contains(&level), "{name}: {level} dB");
        assert!(!rack.rings(), "{name}");
        assert!(peak_of(&out[0][13 * 48_000..]) < 1.0e-5, "{name}");
    }
}

fn loudness_of_noise() -> f32 {
    0.3 / 3.0_f32.sqrt()
}

#[test]
fn extreme_settings_stay_within_bounds() {
    let speed = Speed {
        synced: false,
        hertz: 20.0,
        beats: 1.0,
    };
    let mut s = with(&(0..EFFECTS).collect::<Vec<_>>());
    s.hyper.copies = 7;
    s.hyper.dimension = 1.0;
    s.flanger = FlangerSettings {
        speed,
        depth: 1.0,
        feedback: 1.0,
        phase: 1.0,
        mix: 1.0,
    };
    s.phaser = PhaserSettings {
        speed,
        depth: 1.0,
        frequency: 18_000.0,
        feedback: 1.0,
        phase: 1.0,
        mix: 1.0,
    };
    s.chorus.feedback = 1.0;
    s.delay.feedback = 1.0;
    s.delay.width = 1.0;
    s.delay.mode = 1;
    s.reverb.decay = 20.0;
    s.reverb.high_cut = 20_000.0;
    s.compressor.multiband = true;
    s.shifter.feedback = 1.0;
    s.shifter.mix = 1.0;
    s.utility.width = 2.0;
    s.utility.bass_mono = 500.0;
    // Jumps between everything soft and everything hard, in changing orders.
    let settings = |time: f32| {
        let turn = (time * 7.0) as usize;
        let mut s = if turn.is_multiple_of(3) {
            with(&[turn % EFFECTS])
        } else {
            s
        };
        s.order.rotate_left(turn % EFFECTS);
        s.distortion.kind = turn % DISTORTION_TYPES.len();
        s.reverb.kind = turn % REVERB_TYPES.len();
        s.shifter.mode = turn % SHIFTER_MODES.len();
        s.shifter.shift = (turn % 3) as f32 * 2_500.0;
        s.distortion.drive = (turn % 5) as f32 / 4.0;
        s
    };
    let mut rack = rack_with_room(RATE);
    let out = run(&mut rack, 20.0, settings, noise(0.5));
    for side in out {
        assert!(side.iter().all(|x| x.is_finite()));
        assert!(peak_of(&side) < 60.0, "{}", peak_of(&side));
    }
    // Broken input is not let through, and not remembered.
    let broken = |i: usize| if i == 100 { [f32::NAN; 2] } else { [0.1; 2] };
    let [left, _] = run(&mut rack, 1.0, |_| s, broken);
    assert!(left.iter().all(|x| x.is_finite()));
    assert!(peak_of(&left[40_000..]) > 0.0);
}

#[test]
fn switching_and_reordering_do_not_click() {
    let mut on = with(&[REVERB, DELAY, HYPER]);
    on.reverb.mix = 0.5;
    // The tone itself has corners of 0.0003, fading it within 4 ms makes 0.003, a jump by a
    // tenth 0.1.
    let limit = 0.006;
    let mut turned = on;
    turned.order.reverse();
    let changes: [(&str, EffectSettings); 5] = [
        ("order", turned),
        ("reverb off", with(&[DELAY, HYPER])),
        ("eq on", with(&[REVERB, DELAY, HYPER, EQ])),
        ("all off", with(&[])),
        ("phaser on", with(&[REVERB, DELAY, HYPER, 3])),
    ];
    let changes = changes.map(|(name, other)| (name, on, other));
    // The very first effect, while a note is already playing.
    let firsts = [("first eq", with(&[EQ])), ("first reverb", with(&[REVERB]))];
    let firsts = firsts.map(|(name, other)| (name, with(&[]), other));
    for (name, on, other) in changes.into_iter().chain(firsts) {
        let settings = |time: f32| {
            if (time * 5.0) % 2.0 < 1.0 {
                on
            } else {
                other
            }
        };
        let out = run(&mut rack_with_room(RATE), 2.0, settings, tone(200.0, 0.5));
        let corner = sharpest(&out[0][480..]);
        assert!(corner < limit, "{name}: {corner}");
    }
}

#[test]
fn turning_knobs_does_not_click() {
    let all = [0, 2, 3, 4, DELAY, COMPRESSOR, REVERB, EQ, SHIFTER, UTILITY];
    let base = with(&all);
    let mut other = base;
    other.hyper.rate = 5.0;
    other.hyper.copies = 7;
    other.hyper.size = 1.0;
    other.flanger.depth = 1.0;
    other.phaser.frequency = 200.0;
    other.phaser.mix = 1.0;
    other.chorus.delay = 0.02;
    other.delay.mode = 1;
    other.delay.feedback = 0.8;
    other.compressor.multiband = true;
    other.compressor.threshold = 0.5;
    other.reverb.width = 0.0;
    other.equalizer.bands[0].kind = 1;
    other.equalizer.bands[0].gain = 4.0;
    other.equalizer.bands[1].kind = 2;
    other.reverb.kind = 3;
    other.shifter.mode = 1;
    other.convolver.length = 0.0;
    other.convolver.wait = 0.2;
    other.convolver.width = 0.0;
    other.shifter.shift = 80.0;
    other.shifter.feedback = 0.6;
    other.utility.pan = -1.0;
    other.utility.width = 2.0;
    other.utility.invert = [true, false];
    other.utility.bass_mono = 300.0;
    for which in all {
        let only = |mut s: EffectSettings| {
            s.enabled = with(&[which]).enabled;
            s
        };
        let settings = |time: f32| {
            only(if (time * 4.0) % 2.0 < 1.0 {
                base
            } else {
                other
            })
        };
        let out = run(&mut rack_with_room(RATE), 2.0, settings, tone(200.0, 0.4));
        // A sine of this pitch has corners of 0.0003; a jump by a tenth has 0.1.
        let corner = sharpest(&out[0][480..]);
        assert!(corner < 0.012, "{}: {corner}", EFFECT_NAMES[which]);
    }
}

/// Loudest false tone against the loudest tone, in decibels.
fn false_tones(kind: usize, hz: f32, drive: f32) -> f32 {
    let mut s = with(&[DISTORTION]);
    s.distortion = DistortionSettings {
        kind,
        drive,
        tone: 20_000.0,
        mix: 1.0,
    };
    let out = run(&mut rack_with_room(RATE), 2.0, |_| s, tone(hz, 0.35));
    let len = 48_000;
    let window = |i: usize| {
        let x = std::f32::consts::TAU * i as f32 / len as f32;
        0.358_75 - 0.488_29 * x.cos() + 0.141_28 * (2.0 * x).cos() - 0.011_68 * (3.0 * x).cos()
    };
    let mut samples: Vec<f32> = out[0][out[0].len() - len..]
        .iter()
        .enumerate()
        .map(|(i, x)| x * window(i))
        .collect();
    let fft = RealFftPlanner::new().plan_fft_forward(len);
    let mut spectrum = fft.make_output_vec();
    fft.process(&mut samples, &mut spectrum).unwrap();
    // One bin is one Hertz.
    let (mut right, mut wrong) = (0.0_f32, 0.0_f32);
    for (bin, value) in spectrum.iter().enumerate().skip(20).take(18_000) {
        let off = (bin as f32 / hz - (bin as f32 / hz).round()).abs() * hz;
        if off < 6.0 {
            right = right.max(value.norm());
        } else {
            wrong = wrong.max(value.norm());
        }
    }
    decibels(wrong / right)
}

#[test]
fn distortion_adds_no_false_tones() {
    for (kind, name) in DISTORTION_TYPES.iter().enumerate() {
        // These two are meant to sound broken.
        if (6..8).contains(&kind) {
            continue;
        }
        for (hz, drive, limit) in [
            (220.0, 1.0, -60.0),
            (1_237.0, 0.5, -60.0),
            (1_237.0, 1.0, -40.0),
        ] {
            let level = false_tones(kind, hz, drive);
            println!("{name}, {hz} Hz, drive {drive}: {level:.0} dB");
            assert!(level < limit, "{name}, {hz} Hz, drive {drive}: {level} dB");
        }
    }
}

#[test]
fn echoes_come_in_time() {
    let mut s = with(&[DELAY]);
    s.delay.mix = 1.0;
    s.delay.width = 1.0;
    s.delay.beats = [1.0, 0.5];
    s.delay.feedback = 0.5;
    let click = |i: usize| if i == 0 { [1.0; 2] } else { [0.0; 2] };
    let loudest = |side: &[f32], from: usize| {
        let part = side[from..from + 9_600].iter().enumerate();
        let (at, x) = part.max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap();
        (from + at, x.abs())
    };
    // At 120 beats per minute a quarter note takes 24 000 samples.
    let [left, right] = run(&mut rack_with_room(RATE), 2.0, |_| s, click);
    let (at, first) = loudest(&left, 20_000);
    assert!(at.abs_diff(24_000) < 5, "{at}");
    let (at, second) = loudest(&left, 44_000);
    assert!(at.abs_diff(48_000) < 9, "{at}");
    assert!((0.2..0.6).contains(&(second / first)), "{first} {second}");
    assert!(loudest(&right, 8_000).0.abs_diff(12_000) < 5);

    // Ping-pong starts on the left and answers on the right.
    s.delay.mode = 1;
    s.delay.beats = [0.5; 2];
    let [left, right] = run(&mut rack_with_room(RATE), 2.0, |_| s, click);
    assert!(loudest(&left, 8_000).1 > 0.3 && loudest(&right, 8_000).1 < 0.01);
    assert!(loudest(&right, 20_000).1 > 0.1 && loudest(&left, 20_000).1 < 0.01);

    // Too slow for the memory: half the time still fits the beat.
    s.delay.beats = [32.0; 2];
    assert_eq!(s.delay.time(0, 120.0), 4.0);
}

#[test]
fn reverb_dies_away_as_long_as_the_knob_says() {
    let kinds = 0..REVERB_TYPES.len();
    let rooms = [(0.2, 0.8), (0.5, 2.0), (1.0, 4.0)];
    for (kind, (size, decay)) in kinds.flat_map(|k| rooms.map(|r| (k, r))) {
        let mut s = with(&[REVERB]);
        s.reverb.kind = kind;
        s.reverb.mix = 1.0;
        s.reverb.size = size;
        s.reverb.decay = decay;
        s.reverb.high_cut = 20_000.0;
        let input = noise(0.3);
        let burst = |i: usize| if i < 48_000 { input(i) } else { [0.0; 2] };
        let [left, right] = run(&mut rack_with_room(RATE), 1.0 + decay, |_| s, burst);
        let level = |seconds: f32| {
            let at = ((1.0 + seconds) * RATE) as usize;
            decibels(loudness(&left[at..at + 4_800]))
        };
        let fall = level(0.1 * decay) - level(0.6 * decay);
        assert!(
            (fall - 30.0).abs() < 5.0,
            "type {kind}, {size}, {decay} s: {fall} dB"
        );
        // Left and right have little in common.
        let both: f32 = left.iter().zip(&right).map(|(l, r)| l * r).sum();
        let own: f32 = left.iter().map(|l| l * l).sum();
        assert!((both / own).abs() < 0.3, "{}", both / own);
    }
}

#[test]
fn compressor_follows_threshold_and_ratio() {
    let mut s = with(&[COMPRESSOR]);
    s.compressor.threshold = 0.1;
    s.compressor.ratio = 4.0;
    s.compressor.attack = 0.001;
    let steady = |s: EffectSettings, level: f32| {
        let out = run(&mut rack_with_room(RATE), 1.0, |_| s, tone(1_000.0, level));
        decibels(peak_of(&out[0][24_000..]))
    };
    // 12 dB more input give 3 dB more output.
    let more = steady(s, 0.8) - steady(s, 0.2);
    assert!((more - 3.0).abs() < 0.3, "{more}");
    assert!((steady(s, 0.05) - decibels(0.05)).abs() < 0.1);
    // Three bands without compression sound like none, also where the bands meet.
    s.compressor.multiband = true;
    s.compressor.ratio = 1.0;
    for hz in [60.0, 120.0, 700.0, 2_500.0, 9_000.0] {
        let out = run(&mut rack_with_room(RATE), 1.0, |_| s, tone(hz, 0.3));
        let level = decibels(loudness(&out[0][24_000..]) / (0.3 * 0.5_f32.sqrt()));
        assert!(level.abs() < 0.2, "{hz} Hz: {level} dB");
    }
    // With compression, quiet parts come up and loud ones go down.
    s.compressor.ratio = 8.0;
    assert!(steady(s, 0.01) > decibels(0.01) + 3.0);
    assert!(steady(s, 0.8) < decibels(0.8) - 6.0);
}

#[test]
fn a_flat_equalizer_changes_nothing() {
    let input = noise(0.5);
    let [left, _] = run(&mut rack_with_room(RATE), 0.5, |_| with(&[EQ]), &input);
    for (i, x) in left.iter().enumerate() {
        assert!((x - input(i)[0]).abs() < 1.0e-5);
    }
}

#[test]
fn an_order_with_gaps_is_completed() {
    let start: [usize; EFFECTS] = std::array::from_fn(|i| i);
    assert_eq!(effect_order(&start), start);
    let order = effect_order(&[7, 7, 99, 0, 7, 0, 1, 1, 1, 9, 10, 11]);
    assert_eq!(order, [7, 0, 1, 9, 10, 11, 2, 3, 4, 5, 6, 8]);
}

#[test]
fn every_sample_rate_and_block_length_works() {
    let mut s = with(&(0..EFFECTS).collect::<Vec<_>>());
    s.compressor.multiband = true;
    s.delay.synced = false;
    s.delay.seconds = [2.0; 2];
    s.reverb.size = 1.0;
    s.reverb.wait = 0.25;
    s.chorus.delay = 0.03;
    let input = noise(0.3);
    for rate in [8_000.0, 44_100.0, 96_000.0, 192_000.0] {
        for len in [1, 7, CONTROL_BLOCK] {
            let mut rack = rack_with_room(rate);
            let coefficient = block_coefficient(len, rate);
            let mut loudest = 0.0_f32;
            // Short blocks are slow, so they get less time.
            let blocks = (rate * if len == CONTROL_BLOCK { 3.0 } else { 0.3 }) as usize / len;
            for b in 0..blocks {
                let mut block = [[0.0; CONTROL_BLOCK]; 2];
                let [left, right] = &mut block;
                for (i, (l, r)) in left.iter_mut().zip(right).take(len).enumerate() {
                    [*l, *r] = input(b * len + i);
                }
                rack.process(&s, &mut block, len, rate, 120.0, coefficient);
                for side in &block {
                    assert!(side.iter().all(|x| x.is_finite()));
                    loudest = loudest.max(peak_of(side));
                }
            }
            assert!(
                (0.05..3.0).contains(&loudest),
                "{rate} Hz, {len}: {loudest}"
            );
        }
    }
}

#[test]
fn crushing_sounds_alike_at_every_rate_and_never_mutes_a_note() {
    let mut s = with(&[DISTORTION]);
    s.distortion.drive = 1.0;
    s.distortion.kind = 6;
    // A single note reaches about 0.15.
    let out = run(&mut rack_with_room(RATE), 0.5, |_| s, tone(200.0, 0.15));
    assert!(loudness(&out[0][12_000..]) > 0.05);

    // Held 750 times per second, a tone of 100 Hz gets a mirror image at 650 Hz.
    s.distortion.kind = 7;
    let mirror = |rate: f32| {
        let mut rack = rack_with_room(rate);
        let blocks = rate as usize / CONTROL_BLOCK;
        let (mut re, mut im) = (0.0, 0.0);
        for b in 0..blocks {
            let mut block = [[0.0; CONTROL_BLOCK]; 2];
            let turn = |i: usize, hz: f32| {
                let cycles = f64::from(hz) * (b * CONTROL_BLOCK + i) as f64 / f64::from(rate);
                (cycles.fract() * std::f64::consts::TAU) as f32
            };
            for (i, x) in block[0].iter_mut().enumerate() {
                *x = 0.3 * turn(i, 100.0).sin();
            }
            rack.process(&s, &mut block, CONTROL_BLOCK, rate, 120.0, 1.0);
            for (i, x) in block[0].iter().enumerate() {
                re += x * turn(i, 650.0).cos();
                im += x * turn(i, 650.0).sin();
            }
        }
        2.0 * re.hypot(im) / (blocks * CONTROL_BLOCK) as f32
    };
    let level = mirror(48_000.0);
    assert!(level > 0.02, "{level}");
    for rate in [44_100.0, 96_000.0, 192_000.0] {
        let other = decibels(mirror(rate) / level);
        assert!(other.abs() < 0.5, "{rate}: {other} dB");
    }
}

/// Strength of a tone in a sound.
fn strength(samples: &[f32], hz: f32) -> f32 {
    let (mut re, mut im, mut all) = (0.0, 0.0, 0.0);
    for (i, x) in samples.iter().enumerate() {
        let turn = std::f64::consts::TAU * i as f64 / samples.len() as f64;
        let window = 1.0 - turn.cos();
        let turn = (f64::from(hz) * i as f64 / f64::from(RATE)).fract() * std::f64::consts::TAU;
        re += window * f64::from(*x) * turn.cos();
        im += window * f64::from(*x) * turn.sin();
        all += window;
    }
    (2.0 * re.hypot(im) / all) as f32
}

#[test]
fn the_shifter_moves_tones_and_leaves_no_others() {
    let mut s = with(&[SHIFTER]);
    s.shifter.mix = 1.0;
    let mut measure = |mode: usize, shift: f32, hz: f32, wanted: [f32; 2]| {
        s.shifter.mode = mode;
        s.shifter.shift = shift;
        let out = run(&mut rack_with_room(RATE), 1.5, |_| s, tone(hz, 0.5));
        for (side, wanted) in out.iter().zip(wanted) {
            let late = &side[24_000..];
            let there = decibels(strength(late, wanted) / 0.5);
            assert!(there.abs() < 0.3, "{mode} {hz} by {shift}: {there} dB");
            for other in [hz, 2.0 * hz - wanted] {
                let level = decibels(strength(late, other) / 0.5);
                assert!(level < -45.0, "{mode} {hz} by {shift}, {other}: {level} dB");
            }
        }
    };
    measure(0, 100.0, 440.0, [540.0; 2]);
    measure(1, 100.0, 440.0, [340.0; 2]);
    measure(2, 1_000.0, 3_000.0, [4_000.0, 2_000.0]);
    // Pushed out of what can be heard: gone, and not back as a false tone. What is left is
    // the tone in the other direction, which the allpasses remove only down to here.
    s.shifter.mode = 0;
    s.shifter.shift = 5_000.0;
    let out = run(&mut rack_with_room(RATE), 1.0, |_| s, tone(22_000.0, 0.5));
    let left = decibels(peak_of(&out[0][24_000..]) / 0.5);
    assert!(left < -45.0, "{left} dB");
}

#[test]
fn the_utility_does_what_its_knobs_say() {
    // Both sides differ, with low and high tones.
    let input = |i: usize| [tone(60.0, 0.3)(i)[0], tone(3_000.0, 0.2)(i)[0]];
    let mut s = with(&[UTILITY]);
    let last = |s: EffectSettings| {
        let [l, r] = run(&mut rack_with_room(RATE), 1.0, |_| s, input);
        [l[24_000..].to_vec(), r[24_000..].to_vec()]
    };
    let same = |a: &[f32], b: &[f32], factor: f32| {
        let off = a.iter().zip(b).map(|(a, b)| (a - factor * b).abs());
        assert!(off.fold(0.0, f32::max) < 1.0e-4);
    };
    let [left, right] = last(s);
    let dry: Vec<f32> = (24_000..48_000).map(|i| input(i)[0]).collect();
    same(&left, &dry, 1.0);
    s.utility.width = 0.0;
    let [l, r] = last(s);
    same(&l, &r, 1.0);
    s.utility.width = 1.0;
    s.utility.pan = 1.0;
    s.utility.gain = 2.0;
    s.utility.invert = [false, true];
    let [l, r] = last(s);
    assert_eq!(peak_of(&l), 0.0);
    same(&r, &right, -2.0);
    s = with(&[UTILITY]);
    s.utility.bass_mono = 400.0;
    let [l, r] = last(s);
    let (low_l, low_r) = (strength(&l, 60.0), strength(&r, 60.0));
    assert!((low_l / low_r - 1.0).abs() < 0.1, "{low_l} {low_r}");
    assert!(strength(&r, 3_000.0) > 8.0 * strength(&l, 3_000.0));
}

#[test]
fn shimmer_adds_the_octave_above() {
    let octave = |kind: usize| {
        let mut s = with(&[REVERB]);
        s.reverb.kind = kind;
        s.reverb.mix = 1.0;
        let out = run(&mut rack_with_room(RATE), 3.0, |_| s, tone(500.0, 0.3));
        // The readers jump back regularly, so that the tone stands beside its place too.
        let near = (-6..=6).map(|i| strength(&out[0][48_000..], 1_000.0 + i as f32 * 16.7));
        near.fold(0.0, f32::max)
    };
    assert!(octave(3) > 0.02, "{}", octave(3));
    assert!(octave(0) < 0.001, "{}", octave(0));
}

#[test]
fn another_room_comes_without_a_click() {
    let mut s = with(&[CONVOLVER]);
    s.convolver.mix = 1.0;
    let mut rack = rack_with_room(RATE);
    let sound = tone(200.0, 0.3);
    let mut heard = run(&mut rack, 1.0, |_| s, &sound)[0].clone();
    let steady = step_of(&heard[24_000..]);
    for which in [1, 0, 1] {
        rack.set_room(&ROOM[which]);
        let out = run(&mut rack, 1.0, |_| s, &sound);
        let last = heard.last().copied();
        heard = out[0].clone();
        let joined: Vec<f32> = last.into_iter().chain(heard.iter().copied()).collect();
        // The dry sound comes in between, which is louder than the room.
        assert!(step_of(&joined) < 2.0 * steady.max(0.3 * 0.027), "{which}");
        assert!(peak_of(&heard[24_000..]) > 0.01, "the new room is heard");
    }
}

/// Largest jump between two samples.
fn step_of(samples: &[f32]) -> f32 {
    let steps = samples.windows(2).map(|w| (w[1] - w[0]).abs());
    steps.fold(0.0, f32::max)
}
