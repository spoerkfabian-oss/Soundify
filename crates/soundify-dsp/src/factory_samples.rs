//! The built-in samples of the noise source. All are calculated, none is a recording.

use std::f32::consts::TAU;
use std::sync::{Arc, OnceLock};

use realfft::num_complex::Complex32;
use realfft::RealFftPlanner;

use crate::noise::next_white;
use crate::sample::Sample;

/// Names of the built-in samples, in library order, and whether they are endless textures
/// (true) or attacks to be played once. Append new ones, never reorder.
pub const FACTORY_SAMPLES: [(&str, bool); 6] = [
    ("Vinyl", true),
    ("Wind", true),
    ("Rain", true),
    ("Click", false),
    ("Breath", false),
    ("Mallet", false),
];

const RATE: usize = 44_100;
/// Length of the textures.
const TEXTURE: usize = 3 * RATE;

/// The built-in samples. Built on first use and shared by all instances.
pub fn factory_samples() -> Arc<[Sample]> {
    static LIBRARY: OnceLock<Arc<[Sample]>> = OnceLock::new();
    LIBRARY
        .get_or_init(|| {
            let sounds: [fn(u32) -> Vec<f32>; FACTORY_SAMPLES.len()] =
                [vinyl, wind, rain, click, breath, |_| mallet()];
            FACTORY_SAMPLES
                .iter()
                .zip(sounds)
                .map(|((name, _), sound)| {
                    // Different random numbers for both sides make it wide.
                    let (left, right) = (sound(1), sound(2));
                    let sides = left.iter().chain(&right);
                    let peak = sides.fold(1.0e-6_f32, |p, s| p.max(s.abs()));
                    let [left, right] =
                        [left, right].map(|s| s.iter().map(|s| s / peak).collect::<Vec<_>>());
                    Sample::new(name, RATE as f32, &left, &right)
                })
                .collect()
        })
        .clone()
}

/// Random numbers from 0 to 1.
struct Random(u32);

impl Random {
    fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9) | 1)
    }

    fn next(&mut self) -> f32 {
        (next_white(&mut self.0) + 1.0) * 0.5
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.next()
    }
}

/// Noise that repeats without a seam, with a mean level of 1. `level` is the level at a
/// frequency in Hz.
fn seamless_noise(len: usize, seed: u32, level: impl Fn(f32) -> f32) -> Vec<f32> {
    let mut random = Random::new(seed);
    let transform = RealFftPlanner::<f32>::new().plan_fft_inverse(len);
    let mut bins = transform.make_input_vec();
    let last = bins.len() - 1;
    for (i, bin) in bins.iter_mut().enumerate().take(last).skip(1) {
        let hz = (i * RATE) as f32 / len as f32;
        *bin = Complex32::from_polar(level(hz), random.next() * TAU);
    }
    let mut out = transform.make_output_vec();
    transform
        .process(&mut bins, &mut out)
        .expect("the buffers were made for this transform");
    let mean = (out.iter().map(|s| s * s).sum::<f32>() / len as f32).sqrt();
    out.iter_mut().for_each(|s| *s /= mean.max(1.0e-9));
    out
}

/// A bell curve around `centre`; `width` in octaves.
fn band(hz: f32, centre: f32, width: f32) -> f32 {
    (-((hz / centre).log2() / width).powi(2)).exp()
}

/// Adds a short sound to a texture; what does not fit at the end goes on at the start.
fn add(texture: &mut [f32], start: f32, len: usize, sound: impl Fn(f32) -> f32) {
    let start = (start * texture.len() as f32) as usize;
    for i in 0..len {
        let at = (start + i) % texture.len();
        texture[at] += sound(i as f32 / RATE as f32);
    }
}

fn vinyl(seed: u32) -> Vec<f32> {
    let mut out = seamless_noise(TEXTURE, seed, |hz| 1.0 / (1.0 + hz / 1_500.0));
    out.iter_mut().for_each(|s| *s *= 0.012);
    let mut random = Random::new(seed + 10);
    for _ in 0..90 {
        let level = random.next().powi(4) + 0.03;
        let (pitch, decay) = (random.between(900.0, 5_000.0), random.between(2e3, 7e3));
        add(&mut out, random.next(), 150, |t| {
            level * (-t * decay).exp() * (t * pitch * TAU).cos()
        });
    }
    out
}

fn wind(seed: u32) -> Vec<f32> {
    let mut out = vec![0.0; TEXTURE];
    // Centre, swells per loop, and where in the swell the loop starts.
    let gusts = [
        (260.0, 1.0, 0.0),
        (480.0, 2.0, 0.3),
        (850.0, 1.0, 0.6),
        (1_500.0, 3.0, 0.15),
    ];
    for (i, (centre, swells, start)) in gusts.into_iter().enumerate() {
        let seed = seed + 20 + 2 * i as u32;
        let noise = seamless_noise(TEXTURE, seed, |hz| band(hz, centre, 0.35));
        for (j, (out, s)) in out.iter_mut().zip(&noise).enumerate() {
            let p = j as f32 / TEXTURE as f32;
            let swell = 0.55 + 0.45 * ((p * swells + start) * TAU).sin();
            *out += s * swell * (300.0 / centre).sqrt();
        }
    }
    out
}

fn rain(seed: u32) -> Vec<f32> {
    let mut out = seamless_noise(TEXTURE, seed + 40, |hz| band(hz, 5_000.0, 1.2));
    out.iter_mut().for_each(|s| *s *= 0.06);
    let mut random = Random::new(seed + 50);
    for _ in 0..1_800 {
        let level = random.next().powi(3) * 0.5;
        let (pitch, decay) = (random.between(1.5e3, 8e3), random.between(500.0, 1_800.0));
        add(&mut out, random.next(), 500, |t| {
            level * (-t * decay).exp() * (t * pitch * TAU).sin()
        });
    }
    out
}

fn click(seed: u32) -> Vec<f32> {
    let mut random = seed + 60;
    let decaying = |i: usize| (-(i as f32) / RATE as f32 * 700.0).exp();
    (0..RATE / 25)
        .map(|i| next_white(&mut random) * decaying(i))
        .collect()
}

fn breath(seed: u32) -> Vec<f32> {
    let mut out = seamless_noise(RATE * 2 / 5, seed + 70, |hz| band(hz, 2_600.0, 1.0));
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE as f32;
        *s *= (t / 0.015).min(1.0) * (-t * 14.0).exp();
    }
    out
}

/// Tuned to C4, so that it fits the played note with key tracking.
fn mallet() -> Vec<f32> {
    const C4: f32 = 261.63;
    // Pitch, level and decay of the partials of a wooden bar.
    let partials = [(1.0, 1.0, 14.0), (3.98, 0.5, 40.0), (9.9, 0.3, 110.0)];
    (0..RATE / 2)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let sum = partials.iter().map(|(pitch, level, decay)| {
                level * (-t * decay).exp() * (t * pitch * C4 * TAU).sin()
            });
            sum.sum::<f32>()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_samples_are_loud_and_textures_have_no_seam() {
        for (sample, (name, texture)) in factory_samples().iter().zip(FACTORY_SAMPLES) {
            assert_eq!(sample.name(), name);
            let speed = sample.natural_speed(RATE as f32);
            let view = sample.view(speed);
            let steps = (1.0 / speed) as usize;
            let read = |i: usize| view.read(i as f64 * speed)[0];
            let peak = (0..steps).fold(0.0_f32, |p, i| p.max(read(i).abs()));
            assert!((0.5..1.2).contains(&peak), "{name}: {peak}");
            if texture {
                let largest = (1..steps).fold(0.0_f32, |p, i| p.max((read(i) - read(i - 1)).abs()));
                let seam = (read(0) - read(steps - 1)).abs();
                assert!(seam <= largest, "{name}: {seam} {largest}");
            }
        }
    }
}
