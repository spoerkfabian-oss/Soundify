//! Built-in wavetables beyond the first four, all calculated.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use crate::factory::{mix, saw, square, vowel, HARMONICS};
use crate::wavetable::{Spectrum, Wavetable};

/// Neighbours are blended, so slow changes need few frames.
const FRAMES: usize = 17;
const CYCLE: usize = 2 * HARMONICS;
/// Own wavetables cannot hold this harmonic, and a copy should sound the same.
const HIGHEST: usize = HARMONICS;

/// How a table is calculated for a position from 0 to 1.
enum Recipe {
    /// Strength of every harmonic.
    Sines(fn(f32, f32) -> f32),
    /// Sine and cosine part of every harmonic.
    Harmonics(fn(f32, f32) -> (f32, f32)),
    /// One value of the cycle at a phase from 0 to 1.
    Wave(fn(f32, f32) -> f32),
}
use Recipe::{Harmonics, Sines, Wave};

/// Number of these tables.
pub const COUNT: usize = 36;

/// Names and recipes in library order: append new ones, never reorder.
const TABLES: [(&str, Recipe); COUNT] = [
    // Analog
    ("Pulse Width", Harmonics(|k, x| pulse(k, mix(0.5, 0.03, x)))),
    ("Octave Saws", Sines(octave_saws)),
    ("Resonant Saw", Sines(|k, x| 1.0 / k * resonance(k, x))),
    (
        "Resonant Square",
        Sines(|k, x| odd(k) / k * resonance(k, x)),
    ),
    (
        "Notched Saw",
        Sines(|k, x| 1.0 / k * (PI * k * mix(0.0, 0.3, x)).cos().abs()),
    ),
    (
        "Sync Saw",
        Wave(|p, x| (p * (3.0 * x).exp2()).fract() * 2.0 - 1.0),
    ),
    (
        "Sync Sine",
        Wave(|p, x| (p * (3.0 * x).exp2() * TAU).sin() * (1.0 - p)),
    ),
    (
        "Soft Clip",
        Wave(|p, x| (mix(0.2, 12.0, x * x) * sin(p)).tanh()),
    ),
    // Folded and broken
    (
        "Sine Fold",
        Wave(|p, x| (FRAC_PI_2 * mix(1.0, 7.0, x) * sin(p)).sin()),
    ),
    (
        "Triangle Fold",
        Wave(|p, x| triangle_of(mix(1.0, 9.0, x) * sin(p))),
    ),
    ("Phase Bend", Wave(|p, x| -cos(bent(p, mix(0.5, 0.02, x))))),
    (
        "Phase Resonance",
        Wave(|p, x| 1.0 - (1.0 - p) * (1.0 - cos((p * mix(1.0, 16.0, x)).fract()))),
    ),
    ("Bit Steps", Wave(|p, x| steps(sin(p), mix(12.0, 1.0, x)))),
    (
        "Time Steps",
        Wave(|p, x| sin(steps(p, mix(64.0, 3.0, x.sqrt())))),
    ),
    (
        "Broken Saw",
        Wave(|p, x| steps(p, 8.0) + (p * 8.0).fract() * mix(0.12, -0.6, x)),
    ),
    // Frequency modulation
    ("FM Octave", Wave(|p, x| sin(p + 0.8 * x * sin(2.0 * p)))),
    (
        "FM Fifths",
        Wave(|p, x| sin(2.0 * p + 0.7 * x * sin(3.0 * p))),
    ),
    (
        "FM Metal",
        Wave(|p, x| sin(p + 0.6 * x * sin(7.0 * p + 0.2 * sin(11.0 * p)))),
    ),
    (
        "FM Growl",
        Wave(|p, x| sin(p + x * sin(p + 0.5 * x * sin(2.0 * p)))),
    ),
    (
        "FM Bell",
        Wave(|p, x| {
            0.7 * sin(p + 0.3 * x * sin(14.0 * p)) + 0.3 * sin(4.0 * p + 0.3 * x * sin(9.0 * p))
        }),
    ),
    // Added up
    (
        "Harmonic Sweep",
        Sines(|k, x| (-(k - (6.0 * x).exp2()).powi(2) * 0.8).exp()),
    ),
    (
        "Harmonic Pairs",
        Sines(|k, x| {
            if k == 1.0 {
                0.6
            } else {
                (-(k.log2() - 6.0 * x).powi(2) * 6.0).exp()
            }
        }),
    ),
    (
        "Odd Stack",
        Sines(|k, x| {
            if k <= mix(1.0, 40.0, x * x) {
                odd(k) / k.sqrt()
            } else {
                0.0
            }
        }),
    ),
    ("Drawbars", Sines(drawbars)),
    (
        "Glass",
        Sines(|k, x| {
            if square_number(k) {
                1.0 / k.powf(mix(1.5, 0.3, x))
            } else {
                0.0
            }
        }),
    ),
    (
        "Prime Bell",
        Sines(|k, x| {
            if prime(k) {
                1.0 / k.powf(mix(1.6, 0.4, x))
            } else {
                0.0
            }
        }),
    ),
    ("Electric Piano", Sines(electric_piano)),
    (
        "Brass",
        Sines(|k, x| (-k / mix(1.5, 40.0, x * x)).exp() / k.sqrt()),
    ),
    ("Strings", Sines(strings)),
    // Voices
    (
        "Formant Sweep",
        Sines(|k, x| formant(k, 3.0 * (4.0 * x).exp2(), 1.5) + 0.3 * f32::from(k == 1.0)),
    ),
    (
        "Two Formants",
        Sines(|k, x| {
            formant(k, mix(3.0, 12.0, x), 1.5) + 0.7 * formant(k, mix(30.0, 14.0, x), 2.5)
        }),
    ),
    ("Robot Voice", Sines(|k, x| odd(k) * vowel_level(k, x))),
    (
        "Choir",
        Harmonics(|k, x| turned(vowel_level(k, 1.0 - x), random(k, 1.0))),
    ),
    // Noisy
    (
        "Smeared Saw",
        Harmonics(|k, x| turned(1.0 / k, 3.0 * x * k.ln())),
    ),
    (
        "Dust",
        Harmonics(|k, x| turned(k.powf(mix(-1.2, -0.3, x)), random(k, 2.0))),
    ),
    ("Random Partials", Harmonics(random_partials)),
];

/// Their names.
pub const NAMES: [&str; COUNT] = {
    let mut names = [""; COUNT];
    let mut i = 0;
    while i < COUNT {
        names[i] = TABLES[i].0;
        i += 1;
    }
    names
};

/// Builds all tables, on all cores: this happens while the program starts.
pub fn build() -> Vec<Wavetable> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    let share = COUNT.div_ceil(cores);
    std::thread::scope(|scope| {
        let parts: Vec<_> = TABLES
            .chunks(share)
            .map(|part| scope.spawn(|| part.iter().map(table).collect::<Vec<_>>()))
            .collect();
        parts
            .into_iter()
            .flat_map(|part| part.join().expect("calculating a table does not panic"))
            .collect()
    })
}

fn table((name, recipe): &(&str, Recipe)) -> Wavetable {
    let positions = (0..FRAMES).map(|i| i as f32 / (FRAMES - 1) as f32);
    let spectrum =
        |f: &dyn Fn(f32) -> (f32, f32)| -> Spectrum { (1..HIGHEST).map(|k| f(k as f32)).collect() };
    match recipe {
        Sines(f) => {
            let frames: Vec<_> = positions.map(|x| spectrum(&|k| (f(k, x), 0.0))).collect();
            Wavetable::from_spectra(name, &frames)
        }
        Harmonics(f) => {
            let frames: Vec<_> = positions.map(|x| spectrum(&|k| f(k, x))).collect();
            Wavetable::from_spectra(name, &frames)
        }
        Wave(f) => {
            let cycle = |x| (0..CYCLE).map(|i| f(i as f32 / CYCLE as f32, x)).collect();
            Wavetable::from_cycles(name, &positions.map(cycle).collect::<Vec<_>>())
        }
    }
}

/// Of a phase from 0 to 1.
fn sin(p: f32) -> f32 {
    (p * TAU).sin()
}

fn cos(p: f32) -> f32 {
    (p * TAU).cos()
}

fn odd(k: f32) -> f32 {
    if k % 2.0 == 1.0 {
        1.0
    } else {
        0.0
    }
}

fn pulse(k: f32, width: f32) -> (f32, f32) {
    turned((PI * k * width).sin() / k, 0.0)
}

/// A harmonic with a level and a phase.
fn turned(level: f32, phase: f32) -> (f32, f32) {
    (level * phase.cos(), level * phase.sin())
}

/// More and more saws, each an octave higher.
fn octave_saws(k: f32, x: f32) -> f32 {
    (0..5)
        .map(|octave| {
            let step = (octave as f32).exp2();
            let level = if octave == 0 {
                1.0
            } else {
                (4.0 * x - octave as f32 + 1.0).clamp(0.0, 1.0)
            };
            if k % step == 0.0 {
                level * saw((k / step) as usize)
            } else {
                0.0
            }
        })
        .sum()
}

/// A lowpass with a strong peak that moves up.
fn resonance(k: f32, x: f32) -> f32 {
    let w = k / (6.5 * x + 0.5).exp2();
    1.0 / ((1.0 - w * w).powi(2) + 0.02 * w * w).sqrt()
}

/// A triangle wave of the angle `x` in quarter turns: goes back and forth between -1 and 1.
fn triangle_of(x: f32) -> f32 {
    1.0 - ((x + 1.0).rem_euclid(4.0) - 2.0).abs()
}

/// Runs to the middle of the cycle within `middle` and through the rest slowly.
fn bent(p: f32, middle: f32) -> f32 {
    if p < middle {
        0.5 * p / middle
    } else {
        0.5 + 0.5 * (p - middle) / (1.0 - middle)
    }
}

fn steps(value: f32, count: f32) -> f32 {
    (value * count).round() / count
}

fn drawbars(k: f32, x: f32) -> f32 {
    /// Harmonic, level at the start, in the middle and at the end.
    const BARS: [(f32, [f32; 3]); 9] = [
        (1.0, [0.8, 0.8, 0.8]),
        (2.0, [0.2, 0.8, 0.8]),
        (3.0, [0.0, 0.8, 0.8]),
        (4.0, [0.0, 0.3, 0.8]),
        (6.0, [0.0, 0.0, 0.7]),
        (8.0, [0.0, 0.0, 0.8]),
        (10.0, [0.0, 0.0, 0.6]),
        (12.0, [0.0, 0.0, 0.6]),
        (16.0, [0.0, 0.2, 0.8]),
    ];
    let bar = BARS.iter().find(|(harmonic, _)| *harmonic == k);
    bar.map_or(0.0, |(_, [start, middle, end])| {
        if x < 0.5 {
            mix(*start, *middle, 2.0 * x)
        } else {
            mix(*middle, *end, 2.0 * x - 1.0)
        }
    })
}

fn square_number(k: f32) -> bool {
    k.sqrt().fract() == 0.0
}

fn prime(k: f32) -> bool {
    let k = k as usize;
    k == 1
        || k > 1
            && (2..)
                .take_while(|d| d * d <= k)
                .all(|d| !k.is_multiple_of(d))
}

fn electric_piano(k: f32, x: f32) -> f32 {
    let body = 1.0 / k.powf(3.0 - x);
    let tine = 0.8 * x * formant(k, 14.0, 0.7);
    body * if k > 8.0 { 0.0 } else { 1.0 } + tine
}

/// A saw through the resonances of a wooden body.
fn strings(k: f32, x: f32) -> f32 {
    let body: f32 = [2.5, 4.5, 9.0, 14.0, 26.0]
        .iter()
        .map(|centre| formant(k, centre * mix(0.8, 1.4, x), 0.1 * centre + 0.4))
        .sum();
    (0.25 + body) * mix(saw(k as usize), square(k as usize), 0.3 * x)
}

/// A peak at harmonic `centre`.
fn formant(k: f32, centre: f32, width: f32) -> f32 {
    1.0 / (1.0 + ((k - centre) / width).powi(2)) / k.powf(0.3)
}

fn vowel_level(k: f32, x: f32) -> f32 {
    vowel(x, k)
}

/// An angle that looks random but is always the same.
fn random(k: f32, seed: f32) -> f32 {
    ((k * 12.9898 + seed * 78.233).sin() * 43_758.547).fract() * TAU
}

/// Eight pictures of a few random harmonics, blended.
fn random_partials(k: f32, x: f32) -> (f32, f32) {
    let place = x * 8.0;
    let picture = |i: f32| {
        let chance = random(k, 10.0 + i).abs() / TAU;
        if k == 1.0 || chance > 0.75 {
            k.powf(-0.8)
        } else {
            0.0
        }
    };
    let (a, b) = (picture(place.floor()), picture(place.floor() + 1.0));
    turned(mix(a, b, place.fract()), random(k, 3.0))
}
