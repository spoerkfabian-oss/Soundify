//! The built-in wavetables.

use std::f32::consts::{PI, TAU};
use std::sync::{Arc, OnceLock};

use crate::more_tables;
use crate::wavetable::{Spectrum, Wavetable};

/// Names of the built-in tables, in library order. The order is part of saved sounds:
/// append new tables, never reorder.
pub const FACTORY_NAMES: [&str; FIRST.len() + more_tables::COUNT] = {
    let mut names = [""; FIRST.len() + more_tables::COUNT];
    let mut i = 0;
    while i < names.len() {
        names[i] = if i < FIRST.len() {
            FIRST[i]
        } else {
            more_tables::NAMES[i - FIRST.len()]
        };
        i += 1;
    }
    names
};
const FIRST: [&str; 4] = ["Basic Shapes", "Saw to Square", "Vocal", "Digital FM"];

const FRAMES: usize = 64;
pub(crate) const HARMONICS: usize = 1024;

/// The built-in tables. Built on first use (a moment of work, never on the audio thread) and
/// shared by all instances.
pub fn factory_library() -> Arc<[Wavetable]> {
    static LIBRARY: OnceLock<Arc<[Wavetable]>> = OnceLock::new();
    LIBRARY
        .get_or_init(|| {
            let [shapes, saw_square, vocal, fm] = FIRST;
            let mut all = vec![
                Wavetable::from_spectra(shapes, &frames(basic_shape)),
                Wavetable::from_spectra(saw_square, &frames(saw_to_square)),
                Wavetable::from_spectra(vocal, &frames(|p| sines(|k| vowel(p, k as f32)))),
                Wavetable::from_cycles(fm, &frames(fm_cycle)),
            ];
            all.append(&mut more_tables::build());
            all.into()
        })
        .clone()
}

/// Calls `make` with the position (0 to 1) of every frame.
fn frames<T>(make: impl Fn(f32) -> T) -> Vec<T> {
    (0..FRAMES)
        .map(|i| make(i as f32 / (FRAMES - 1) as f32))
        .collect()
}

/// Sine amplitudes for harmonics 1, 2, 3, ...
fn sines(amplitude: impl Fn(usize) -> f32) -> Spectrum {
    (1..=HARMONICS).map(|k| (amplitude(k), 0.0)).collect()
}

pub(crate) fn mix(a: f32, b: f32, amount: f32) -> f32 {
    a + (b - a) * amount
}

fn sine(k: usize) -> f32 {
    if k == 1 {
        1.0
    } else {
        0.0
    }
}

fn triangle(k: usize) -> f32 {
    let sign = match k % 4 {
        1 => 1.0,
        3 => -1.0,
        _ => return 0.0,
    };
    sign * 8.0 / (PI * PI * (k * k) as f32)
}

pub(crate) fn saw(k: usize) -> f32 {
    2.0 / (PI * k as f32)
}

pub(crate) fn square(k: usize) -> f32 {
    if k % 2 == 1 {
        4.0 / (PI * k as f32)
    } else {
        0.0
    }
}

/// Sine, triangle, saw, square, evenly spaced.
fn basic_shape(position: f32) -> Spectrum {
    let shapes = [sine, triangle, saw, square];
    let p = position * (shapes.len() - 1) as f32;
    let i = (p as usize).min(shapes.len() - 2);
    sines(|k| mix(shapes[i](k), shapes[i + 1](k), p - i as f32))
}

/// A saw whose even harmonics fade out until it is a square.
fn saw_to_square(position: f32) -> Spectrum {
    sines(|k| mix(saw(k), square(k), position))
}

/// Formants (centre in Hz, level) of the vowels A, E, I, O, U.
pub(crate) const VOWELS: [[(f32, f32); 3]; 5] = [
    [(800.0, 1.0), (1150.0, 0.5), (2900.0, 0.12)],
    [(400.0, 1.0), (1700.0, 0.35), (2600.0, 0.2)],
    [(300.0, 1.0), (2200.0, 0.3), (3000.0, 0.25)],
    [(450.0, 1.0), (800.0, 0.4), (2830.0, 0.1)],
    [(325.0, 1.0), (700.0, 0.2), (2530.0, 0.05)],
];
/// The note (A2) at which the formants sit at their natural frequencies.
const VOWEL_PITCH_HZ: f32 = 110.0;
const FORMANT_WIDTH_HZ: f32 = 110.0;

/// Level of harmonic `k` of a voice that moves through A, E, I, O, U.
pub(crate) fn vowel(position: f32, k: f32) -> f32 {
    let p = position * (VOWELS.len() - 1) as f32;
    let i = (p as usize).min(VOWELS.len() - 2);
    let blend = p - i as f32;
    let hz = k * VOWEL_PITCH_HZ;
    let formants: f32 = VOWELS[i]
        .iter()
        .zip(&VOWELS[i + 1])
        .map(|(&(f0, g0), &(f1, g1))| {
            let distance = (hz - mix(f0, f1, blend)) / FORMANT_WIDTH_HZ;
            mix(g0, g1, blend) / (1.0 + distance * distance)
        })
        .sum();
    // The voice source itself gets darker towards high harmonics.
    formants / k.sqrt()
}

/// Sine modulated by a sine at three times its pitch, from clean to harsh.
fn fm_cycle(position: f32) -> Vec<f32> {
    const LEN: usize = 2 * HARMONICS;
    const RATIO: f32 = 3.0;
    const MAX_INDEX: f32 = 8.0;
    (0..LEN)
        .map(|i| {
            let p = i as f32 / LEN as f32 * TAU;
            (p + position * MAX_INDEX * (RATIO * p).sin()).sin()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cycle(table: usize, position: f32) -> Vec<f32> {
        let mut out = vec![0.0; 256];
        factory_library()[table].draw_cycle(position, &mut out);
        out
    }

    #[test]
    fn names_match_the_tables() {
        let names: Vec<_> = factory_library()
            .iter()
            .map(|t| t.name().to_owned())
            .collect();
        assert_eq!(names, FACTORY_NAMES);
    }

    #[test]
    fn basic_shapes_run_from_sine_over_triangle_and_saw_to_square() {
        let at = |pos: f32, sample: usize| cycle(0, pos)[sample];
        assert!((at(0.0, 32) - 0.707).abs() < 0.01, "sine");
        assert!((at(1.0 / 3.0, 32) - 0.5).abs() < 0.01, "triangle");
        assert!(
            (at(2.0 / 3.0, 64) / at(2.0 / 3.0, 32) - 2.0 / 3.0).abs() < 0.02,
            "saw"
        );
        assert!((at(1.0, 32) - at(1.0, 96)).abs() < 0.01, "square is flat");
    }

    #[test]
    fn every_frame_is_audible_and_not_too_loud() {
        for table in factory_library().iter() {
            for i in 0..=20 {
                let mut out = [0.0; 1024];
                table.draw_cycle(i as f32 / 20.0, &mut out);
                let peak = out.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
                assert!((0.3..1.05).contains(&peak), "{} {i}: {peak}", table.name());
            }
        }
    }
}
