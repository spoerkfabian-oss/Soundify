//! Noise source, one per note, with independent noise on both sides.

use crate::oscillator::StereoBlock;
use crate::patch::NoiseSettings;
use crate::smoothing::Smoother;

/// Names of the kinds of noise. The order is part of saved sounds: never reorder.
pub const NOISE_KINDS: [&str; 2] = ["White", "Pink"];

/// Brings pink noise to the loudness (RMS) of the white noise it is made from.
const PINK_GAIN: f32 = 0.3357;
/// Paul Kellet's filter: three lowpasses (feedback, input gain) and a direct part add up to
/// a slope of 3 dB per octave.
const PINK_POLES: [(f32, f32); 3] = [
    (0.99765, 0.099_046),
    (0.963, 0.296_516_4),
    (0.57, 1.052_691_3),
];
const PINK_DIRECT: f32 = 0.1848;

/// What the noise does during one control block. Shared by all notes.
#[derive(Debug, Clone, Copy)]
pub struct NoiseBlock {
    gain: f32,
    /// Share of pink noise at the start and the end, 0 to 1.
    pink_from: f32,
    pink_to: f32,
}

/// Follows the noise settings without steps.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoiseControl {
    level: Smoother,
    pink: Smoother,
    last_pink: f32,
}

impl NoiseControl {
    /// Prepares the next block. `coefficient` is how far to move towards the settings
    /// (1 = jump).
    pub fn next_block(&mut self, s: &NoiseSettings, coefficient: f32) -> NoiseBlock {
        let level = if s.enabled { s.level } else { 0.0 };
        let pink_to = self
            .pink
            .follow(if s.kind == 0 { 0.0 } else { 1.0 }, coefficient);
        let last = std::mem::replace(&mut self.last_pink, pink_to);
        NoiseBlock {
            // As loud per side as an oscillator in the centre.
            gain: self.level.follow(level, coefficient) * std::f32::consts::FRAC_1_SQRT_2,
            pink_from: if coefficient >= 1.0 { pink_to } else { last },
            pink_to,
        }
    }
}

/// The noise of one note.
#[derive(Debug, Clone, Copy, Default)]
pub struct Noise {
    random: u32,
    /// State of the pink filter per side.
    filters: [[f32; PINK_POLES.len()]; 2],
    gain: f32,
}

impl Noise {
    /// Gets ready for a note that starts from silence. Notes with different seeds get
    /// unrelated noise, so chords do not add up to one loud noise.
    pub fn start(&mut self, block: &NoiseBlock, velocity: f32, seed: u64) {
        *self = Self {
            // Multiplying spreads neighbouring seeds; zero would silence the generator.
            random: (seed as u32).wrapping_mul(0x9E37_79B9) | 1,
            filters: Default::default(),
            gain: block.gain * velocity,
        };
    }

    /// Adds `len` samples (at most a control block) to `out`.
    pub fn render(&mut self, block: &NoiseBlock, velocity: f32, len: usize, out: &mut StereoBlock) {
        let target = block.gain * velocity;
        let mut gain = std::mem::replace(&mut self.gain, target);
        if gain == 0.0 && target == 0.0 {
            return;
        }
        let per_sample = 1.0 / len.max(1) as f32;
        let gain_step = (target - gain) * per_sample;
        let mut pink = block.pink_from;
        let pink_step = (block.pink_to - pink) * per_sample;
        let [left, right] = out;
        let [filter_left, filter_right] = &mut self.filters;
        for (l, r) in left.iter_mut().zip(right).take(len) {
            for (side, filter) in [(l, &mut *filter_left), (r, &mut *filter_right)] {
                let white = next_white(&mut self.random);
                let pinked = next_pink(filter, white);
                *side += (white + (pinked - white) * pink) * gain;
            }
            gain += gain_step;
            pink += pink_step;
        }
    }
}

/// Evenly distributed from -1 to 1.
#[inline]
fn next_white(state: &mut u32) -> f32 {
    // xorshift32
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state as i32 as f32 * (1.0 / 2_147_483_648.0)
}

#[inline]
fn next_pink(filter: &mut [f32; PINK_POLES.len()], white: f32) -> f32 {
    let mut sum = white * PINK_DIRECT;
    for (state, (feedback, input)) in filter.iter_mut().zip(PINK_POLES) {
        *state = *state * feedback + white * input;
        sum += *state;
    }
    sum * PINK_GAIN
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEN: usize = 1 << 18;

    fn noise(pink: bool) -> Vec<f32> {
        let (mut state, mut filter) = (1, [0.0; 3]);
        (0..LEN)
            .map(|_| {
                let white = next_white(&mut state);
                if pink {
                    next_pink(&mut filter, white)
                } else {
                    white
                }
            })
            .collect()
    }

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|s| s * s).sum::<f32>() / s.len() as f32).sqrt()
    }

    /// Mean power per FFT bin in dB between two bins of a 4096-point transform.
    fn power_db(samples: &[f32], bins: std::ops::Range<usize>) -> f32 {
        let fft = realfft::RealFftPlanner::<f32>::new().plan_fft_forward(4096);
        let mut out = fft.make_output_vec();
        let mut sum = 0.0;
        for chunk in samples.chunks_exact(4096) {
            fft.process(&mut chunk.to_vec(), &mut out).unwrap();
            sum += out[bins.clone()].iter().map(|b| b.norm_sqr()).sum::<f32>();
        }
        10.0 * (sum / bins.len() as f32).log10()
    }

    #[test]
    fn white_and_pink_are_equally_loud() {
        let (white, pink) = (rms(&noise(false)), rms(&noise(true)));
        assert!((white - 0.577).abs() < 0.01, "{white}");
        assert!((pink / white - 1.0).abs() < 0.05, "{pink} {white}");
    }

    #[test]
    fn white_is_flat_and_pink_falls_by_3_db_per_octave() {
        // Five octaves apart.
        let (low, high) = (32..64, 1024..2048);
        let white = noise(false);
        let slope = power_db(&white, high.clone()) - power_db(&white, low.clone());
        assert!(slope.abs() < 0.7, "white {slope}");
        let pink = noise(true);
        let slope = power_db(&pink, high) - power_db(&pink, low);
        assert!((slope + 15.0).abs() < 1.5, "pink {slope}");
    }
}
