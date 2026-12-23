//! Noise source, one per note: calculated noise, independent on both sides, or a sample.

use crate::oscillator::StereoBlock;
use crate::patch::{NoiseSettings, NoiseSound};
use crate::sample::{Sample, SampleRef, Samples};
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

/// Pitch that plays samples as recorded, in Hz.
const C4: f32 = 261.625_58;

/// What a note plays. A change of it is faded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Source {
    #[default]
    Noise,
    Sample(SampleRef),
    Nothing,
}

/// What the noise does during one control block. Shared by all notes.
#[derive(Debug, Clone, Copy)]
pub struct NoiseBlock {
    source: Source,
    /// Speed of samples: pitch factor, and the part that depends on the note.
    ratio: f32,
    key_tracking: bool,
    start: f64,
    looped: bool,
    sample_rate: f32,
    gain: f32,
    /// Share of pink noise at the start and the end, 0 to 1.
    pink_from: f32,
    pink_to: f32,
}

/// Follows the noise settings without steps.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoiseControl {
    level: Smoother,
    semitones: Smoother,
    pink: Smoother,
    last_pink: f32,
}

impl NoiseControl {
    /// Prepares the next block. `coefficient` is how far to move towards the settings
    /// (1 = jump).
    pub fn next_block(
        &mut self,
        s: &NoiseSettings,
        samples: &Samples,
        sample_rate: f32,
        coefficient: f32,
    ) -> NoiseBlock {
        let source = match s.sound {
            NoiseSound::Noise => Source::Noise,
            NoiseSound::Sample(index) => Source::Sample(SampleRef::BuiltIn(index)),
            NoiseSound::OwnSample => samples.own().map_or(Source::Nothing, Source::Sample),
        };
        let level = if s.enabled { s.level } else { 0.0 };
        let pink_to = self
            .pink
            .follow(if s.kind == 0 { 0.0 } else { 1.0 }, coefficient);
        let last = std::mem::replace(&mut self.last_pink, pink_to);
        NoiseBlock {
            source,
            ratio: (self.semitones.follow(s.semitones, coefficient) / 12.0).exp2(),
            key_tracking: s.key_tracking,
            start: f64::from(s.start),
            looped: s.looped,
            sample_rate,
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
    source: Source,
    /// Place in the sample, 0 to 1; 1 after its end.
    phase: f64,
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
            source: block.source,
            phase: block.start,
        };
    }

    /// Adds `len` samples (at most a control block) to `out`. `note` is the played pitch in
    /// cycles per sample.
    pub fn render(
        &mut self,
        block: &NoiseBlock,
        samples: &Samples,
        note: f32,
        velocity: f32,
        len: usize,
        out: &mut StereoBlock,
    ) {
        // Switching the source would click: fade out in this block, switch, fade in in the
        // next.
        let switching = self.source != block.source;
        let target = if switching {
            0.0
        } else {
            block.gain * velocity
        };
        let from = std::mem::replace(&mut self.gain, target);
        if from != 0.0 || target != 0.0 {
            match self.source {
                Source::Noise => self.render_noise(block, from, target, len, out),
                Source::Sample(sample) => {
                    let sample = samples.get(sample);
                    self.render_sample(block, sample, note, [from, target], len, out);
                }
                Source::Nothing => {}
            }
        }
        if switching {
            self.source = block.source;
            self.phase = block.start;
        }
    }

    fn render_sample(
        &mut self,
        block: &NoiseBlock,
        sample: Option<&Sample>,
        note: f32,
        [from, to]: [f32; 2],
        len: usize,
        out: &mut StereoBlock,
    ) {
        let Some(sample) = sample else {
            return;
        };
        let tracking = if block.key_tracking {
            note * block.sample_rate / C4
        } else {
            1.0
        };
        let speed = sample.natural_speed(block.sample_rate) * f64::from(block.ratio * tracking);
        let view = sample.view(speed);
        let mut gain = from;
        let gain_step = (to - from) / len.max(1) as f32;
        let [left, right] = out;
        for (l, r) in left.iter_mut().zip(right).take(len) {
            if self.phase >= 1.0 {
                if !block.looped {
                    return;
                }
                self.phase = self.phase.fract();
            }
            let end = if block.looped {
                1.0
            } else {
                view.end_gain(self.phase)
            };
            let [a, b] = view.read(self.phase);
            *l += a * gain * end;
            *r += b * gain * end;
            self.phase += speed;
            gain += gain_step;
        }
    }

    fn render_noise(
        &mut self,
        block: &NoiseBlock,
        mut gain: f32,
        target: f32,
        len: usize,
        out: &mut StereoBlock,
    ) {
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
pub(crate) fn next_white(state: &mut u32) -> f32 {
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
