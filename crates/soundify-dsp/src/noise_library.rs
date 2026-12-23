//! The built-in noises. All are computed, so no recording needs a licence.

use std::f32::consts::TAU;
use std::sync::{Arc, OnceLock};

use realfft::num_complex::Complex;
use realfft::RealFftPlanner;

use crate::noise_sample::{NoiseSample, NOISE_RATE};

/// Names of the noises; "Off" stands for the white or pink noise generator. The order is part
/// of saved sounds: never reorder. The first [`ATTACKS`] after "Off" play once.
pub const NOISE_SAMPLES: [&str; 13] = [
    "Off", "Click", "Knock", "Pluck", "Hammer", "Chiff", "Metal", "Air", "Wind", "Rain", "Vinyl",
    "Bow", "Machine",
];
/// How many of the noises are attacks.
const ATTACKS: usize = 6;

/// Length of the textures: 2.7 seconds.
const LOOP: usize = 1 << 18;
/// Silence before an attack, for the ringing of the filters.
const LEAD: usize = 64;
/// The attacks with a pitch have that of middle C, so that they are in tune when they follow
/// the keys.
const MIDDLE_C: f32 = 261.626;

/// The built-in noises without "Off". Built on first use (a moment of work, never on the
/// audio thread) and shared by all instances.
pub fn noise_library() -> Arc<[NoiseSample]> {
    static LIBRARY: OnceLock<Arc<[NoiseSample]>> = OnceLock::new();
    LIBRARY
        .get_or_init(|| {
            let make: [fn() -> Vec<f32>; NOISE_SAMPLES.len() - 1] = [
                click, knock, pluck, hammer, chiff, metal, air, wind, rain, vinyl, bow, machine,
            ];
            // Independent of each other, so all cores can help.
            std::thread::scope(|scope| {
                let threads: Vec<_> = make
                    .into_iter()
                    .enumerate()
                    .map(|(i, make)| {
                        scope.spawn(move || {
                            let looped = i >= ATTACKS;
                            NoiseSample::new(&leveled(make(), looped), looped)
                        })
                    })
                    .collect();
                let silence = || NoiseSample::new(&[0.0; 1024], false);
                threads
                    .into_iter()
                    .map(|t| t.join().unwrap_or_else(|_| silence()))
                    .collect()
            })
        })
        .clone()
}

/// Textures get the same loudness, a little below white noise; attacks the same peak.
fn leveled(mut samples: Vec<f32>, looped: bool) -> Vec<f32> {
    let peak = samples.iter().fold(1.0e-9_f32, |p, s| p.max(s.abs()));
    let power = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    let gain = if looped {
        // Single loud crackles must not stand out too much.
        (0.4 / power.sqrt().max(1.0e-9)).min(1.6 / peak)
    } else {
        1.0 / peak
    };
    samples.iter_mut().for_each(|s| *s *= gain);
    samples
}

struct Random(u32);

impl Random {
    /// 0 to 1.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / 4_294_967_296.0
    }

    /// -1 to 1.
    fn both(&mut self) -> f32 {
        self.next() * 2.0 - 1.0
    }
}

/// Noise that fits to its own beginning. `level` gives the loudness at a frequency in Hz.
fn shaped(len: usize, seed: u32, level: impl Fn(f32) -> f32) -> Vec<f32> {
    let mut random = Random(seed);
    let fft = RealFftPlanner::<f32>::new().plan_fft_inverse(len);
    let mut spectrum = fft.make_input_vec();
    let last = spectrum.len() - 1;
    for (i, bin) in spectrum.iter_mut().enumerate() {
        let hz = i as f32 * NOISE_RATE / len as f32;
        let phase = random.next() * TAU;
        // The first and the last bin have to be real.
        if i > 0 && i < last && hz < 24_000.0 {
            *bin = Complex::from_polar(level(hz), phase);
        }
    }
    let mut out = fft.make_output_vec();
    let _ = fft.process(&mut spectrum, &mut out);
    let power = out.iter().map(|s| s * s).sum::<f32>() / len as f32;
    let gain = 1.0 / power.sqrt().max(1.0e-9);
    out.iter_mut().for_each(|s| *s *= gain);
    out
}

/// A soft band around `center` Hz; a larger `narrow` makes it narrower.
fn band(hz: f32, center: f32, narrow: f32) -> f32 {
    let octaves = (hz / center).log2();
    (-(octaves * narrow).powi(2)).exp()
}

/// Adds a tone that dies away, starting at sample `start`. In a loop it goes on at the
/// beginning.
fn strike(out: &mut [f32], start: usize, hz: f32, seconds: f32, level: f32) {
    let len = out.len();
    // Until it is 60 dB down.
    let end = ((seconds * 7.0 * NOISE_RATE) as usize).min(len);
    for i in 0..end {
        let t = i as f32 / NOISE_RATE;
        out[(start + i) % len] += level * (-t / seconds).exp() * (TAU * hz * t).sin();
    }
}

/// An attack of `len` samples from `sound(seconds, random number from -1 to 1)`.
fn attack(len: usize, mut sound: impl FnMut(f32, f32) -> f32) -> Vec<f32> {
    let mut random = Random(77);
    let mut out = vec![0.0; len];
    for (i, s) in out.iter_mut().skip(LEAD).enumerate() {
        *s = sound(i as f32 / NOISE_RATE, random.both());
    }
    out
}

/// Fades the last eighth, so that an attack ends in silence.
fn ended(mut out: Vec<f32>) -> Vec<f32> {
    let len = out.len();
    let fade = len / 8;
    for (i, s) in out.iter_mut().rev().take(fade).enumerate() {
        *s *= i as f32 / fade as f32;
    }
    out
}

fn click() -> Vec<f32> {
    ended(attack(1 << 12, |t, r| r * (-t / 0.0005).exp()))
}

fn knock() -> Vec<f32> {
    let mut out = attack(1 << 15, |t, r| 0.4 * r * (-t / 0.001).exp());
    for (hz, seconds, level) in [(185.0, 0.03, 1.0), (322.0, 0.018, 0.6), (561.0, 0.01, 0.4)] {
        strike(&mut out, LEAD, hz, seconds, level);
    }
    ended(out)
}

fn pluck() -> Vec<f32> {
    let mut out = attack(1 << 15, |t, r| 0.5 * r * (-t / 0.0015).exp());
    for k in 1..=24 {
        let k = k as f32;
        // Plucked near the end of the string: some harmonics are missing.
        let level = (k * 0.55).sin().abs() / k;
        strike(&mut out, LEAD, MIDDLE_C * k, 0.07 / k.sqrt(), level);
    }
    ended(out)
}

fn hammer() -> Vec<f32> {
    let mut out = attack(1 << 15, |t, r| 0.3 * r * (-t / 0.002).exp());
    for (hz, seconds, level) in [
        (92.0, 0.03, 1.0),
        (240.0, 0.015, 0.5),
        (1_180.0, 0.005, 0.35),
        (2_730.0, 0.003, 0.25),
    ] {
        strike(&mut out, LEAD, hz, seconds, level);
    }
    ended(out)
}

fn chiff() -> Vec<f32> {
    let len = 1 << 15;
    let breath = shaped(len, 5, |hz| {
        band(hz, 3_200.0, 1.2) + 0.5 * band(hz, 2.0 * MIDDLE_C, 6.0)
    });
    let mut breath = breath.into_iter();
    ended(attack(len, |t, _| {
        let level = (1.0 - (-t / 0.008).exp()) * (-t / 0.05).exp();
        breath.next().unwrap_or(0.0) * level
    }))
}

fn metal() -> Vec<f32> {
    let mut out = attack(1 << 17, |t, r| 0.3 * r * (-t / 0.001).exp());
    for (ratio, seconds, level) in [
        (2.0, 0.22, 0.7),
        (2.94, 0.2, 1.0),
        (4.18, 0.16, 0.8),
        (5.43, 0.13, 0.7),
        (6.79, 0.1, 0.6),
        (8.21, 0.08, 0.5),
        (10.6, 0.06, 0.4),
        (14.3, 0.04, 0.3),
    ] {
        strike(&mut out, LEAD, MIDDLE_C * ratio, seconds, level);
    }
    ended(out)
}

fn air() -> Vec<f32> {
    shaped(LOOP, 11, |hz| {
        let low = hz / 3_000.0;
        low / (1.0 + low * low).sqrt() / (1.0 + (hz / 12_000.0).powi(2))
            + 0.5 * band(hz, 7_500.0, 2.0)
    })
}

/// A slow movement from 0 to 1 that repeats with the loop.
fn slow(i: usize, waves: usize, start: f32) -> f32 {
    0.5 + 0.5 * ((i * waves % LOOP) as f32 / LOOP as f32 * TAU + start).sin()
}

fn wind() -> Vec<f32> {
    let mut out = shaped(LOOP, 21, |hz| 0.4 * band(hz, 200.0, 0.8));
    for (seed, hz, waves, start) in [
        (22, 330.0, 1, 0.0),
        (23, 520.0, 2, 2.1),
        (24, 830.0, 3, 4.0),
    ] {
        let whistle = shaped(LOOP, seed, |f| band(f, hz, 4.0));
        for (i, (s, w)) in out.iter_mut().zip(whistle).enumerate() {
            *s += w * slow(i, waves, start).powi(2);
        }
    }
    out
}

fn rain() -> Vec<f32> {
    let mut out = shaped(LOOP, 31, |hz| 0.12 * band(hz, 6_000.0, 0.7));
    let mut random = Random(32);
    for _ in 0..1_400 {
        let start = (random.next() * LOOP as f32) as usize;
        let hz = 1_500.0 * (random.next() * 2.6).exp2();
        let level = 1.5 * random.next().powi(3);
        strike(&mut out, start, hz, 0.0015, level);
    }
    out
}

fn vinyl() -> Vec<f32> {
    let mut out = shaped(LOOP, 41, |hz| {
        0.1 * band(hz, 60.0, 1.5) + 0.05 / (1.0 + hz / 2_000.0)
    });
    out.iter_mut().for_each(|s| *s *= 0.05);
    let mut random = Random(42);
    for i in 0..220 {
        let start = (random.next() * LOOP as f32) as usize;
        let hz = 900.0 * (random.next() * 3.0).exp2();
        // Many small crackles and a few pops.
        let level = if i < 6 {
            1.0
        } else {
            0.35 * random.next().powi(2)
        };
        strike(&mut out, start, hz, 0.0004, level * random.both().signum());
    }
    out
}

/// How often the bow sticks and slips in the loop: close to 110 Hz.
const SLIPS: usize = 300;

fn bow() -> Vec<f32> {
    let mut out = shaped(LOOP, 51, |hz| band(hz, 2_400.0, 0.8));
    for (i, s) in out.iter_mut().enumerate() {
        let slip = (i * SLIPS % LOOP) as f32 / LOOP as f32;
        // Quick rise, slow fall, and slowly changing pressure.
        let rub = (slip * 12.0).min(1.0) * (1.0 - slip).powi(2);
        *s *= rub * (0.6 + 0.4 * slow(i, 3, 1.0));
    }
    out
}

fn machine() -> Vec<f32> {
    let mut out = shaped(LOOP, 61, |hz| 0.25 * band(hz, 1_400.0, 0.7));
    let mut random = Random(62);
    // A hum at 50 Hz with uneven harmonics.
    for harmonic in 1..=30 {
        let level = random.next() / (harmonic as f32).sqrt();
        let start = random.next() * TAU;
        for (i, s) in out.iter_mut().enumerate() {
            let phase = (i * 137 * harmonic % LOOP) as f32 / LOOP as f32;
            *s += level * (phase * TAU + start).sin();
        }
    }
    for beat in 0..24 {
        let level = if beat % 4 == 0 { 2.0 } else { 1.0 };
        for hz in [1_900.0, 3_300.0, 4_700.0] {
            strike(&mut out, beat * LOOP / 24, hz, 0.004, level);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::noise_sample::NoisePlayer;

    /// Seconds of a noise at its natural pitch and 48 kHz.
    fn play(sample: &NoiseSample, seconds: f32) -> Vec<f32> {
        let mut player = NoisePlayer::start(sample, 0);
        let mut out = vec![0.0; (seconds * 48_000.0) as usize];
        for block in out.chunks_mut(32) {
            let len = block.len();
            player.render(sample, 2.0, len, |i, l, _| block[i] = l);
        }
        out
    }

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|s| s * s).sum::<f32>() / s.len() as f32).sqrt()
    }

    #[test]
    fn every_noise_is_audible_and_not_too_loud() {
        let library = noise_library();
        assert_eq!(library.len(), NOISE_SAMPLES.len() - 1);
        for (name, sample) in NOISE_SAMPLES[1..].iter().zip(library.iter()) {
            let out = play(sample, 2.7);
            let peak = out.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
            assert!((0.5..2.2).contains(&peak), "{name}: peak {peak}");
            let end = rms(&out[out.len() - 4_800..]);
            if sample.is_looped() {
                assert!((0.02..0.45).contains(&rms(&out)), "{name}: {}", rms(&out));
                assert!(end > 0.01, "{name} goes on");
            } else {
                assert_eq!(end, 0.0, "{name} ends");
                assert!(out[0].abs() < 0.02, "{name} starts with a step");
            }
        }
    }
}
