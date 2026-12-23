//! Recorded-like noises: how they are stored and read. [`crate::noise_library`] makes them.

use realfft::num_complex::Complex;
use realfft::RealFftPlanner;

/// Samples per second of the noises at their natural pitch. Twice the usual rate, so that
/// reading between the samples is exact enough.
pub const NOISE_RATE: f32 = 96_000.0;
/// Versions for higher pitches. Each pair halves the rate.
const LEVELS: usize = 14;
/// Cycles per stored sample up to which a version has sound; it fades out from the first.
const BAND: (f32, f32) = (0.1875, 0.2083);
/// A version may be read in steps up to this one: its highest tone then reaches half the
/// sample rate.
const LONGEST_STEP: f32 = 0.5 / BAND.1;

/// One noise, ready to be played at any pitch without aliasing.
#[derive(Debug)]
pub struct NoiseSample {
    looped: bool,
    len: usize,
    levels: Vec<Level>,
}

#[derive(Debug)]
struct Level {
    /// Share of the original rate.
    ratio: f32,
    /// What the largest stored number stands for.
    scale: f32,
    /// 16 bit, because the noises are long.
    samples: Vec<i16>,
}

impl NoiseSample {
    /// Prepares samples at [`NOISE_RATE`]. The length must be a power of two of at least
    /// 1024. A looped noise has to fit to its own beginning. Slow and allocates.
    pub fn new(samples: &[f32], looped: bool) -> Self {
        let len = samples.len();
        let mut planner = RealFftPlanner::<f32>::new();
        let forward = planner.plan_fft_forward(len);
        let mut spectrum = forward.make_output_vec();
        // Fails only for buffers of a wrong size.
        let _ = forward.process(&mut samples.to_vec(), &mut spectrum);
        let levels = (0..LEVELS).map(|i| {
            // 1, 3/4, 1/2, 3/8 …: lengths that transform fast.
            let ratio = [1.0, 0.75][i % 2] / (1 << (i / 2)) as f32;
            let size = (len as f32 * ratio) as usize;
            let backward = planner.plan_fft_inverse(size);
            let mut part = backward.make_input_vec();
            for (i, (to, from)) in part.iter_mut().zip(&spectrum).enumerate() {
                let place = i as f32 / size as f32;
                let gain = ((BAND.1 - place) / (BAND.1 - BAND.0)).clamp(0.0, 1.0);
                *to = *from * gain / len as f32;
            }
            if let Some(constant) = part.first_mut() {
                *constant = Complex::default();
            }
            let mut out = backward.make_output_vec();
            let _ = backward.process(&mut part, &mut out);
            let peak = out.iter().fold(1.0e-9_f32, |p, s| p.max(s.abs()));
            Level {
                ratio,
                scale: peak / f32::from(i16::MAX),
                samples: out
                    .iter()
                    .map(|s| (s / peak * f32::from(i16::MAX)) as i16)
                    .collect(),
            }
        });
        let levels = levels.collect();
        Self {
            looped,
            len,
            levels,
        }
    }

    /// True for textures without an end, false for short attacks.
    pub fn is_looped(&self) -> bool {
        self.looped
    }

    /// The version for steps of `step` original samples, and the step that is possible: far
    /// above all hearing the pitch stops rising.
    fn level(&self, step: f32) -> (usize, f32) {
        let fits = |l: &Level| step * l.ratio <= LONGEST_STEP;
        match self.levels.iter().position(fits) {
            Some(i) => (i, step),
            None => {
                let last = self.levels.len().saturating_sub(1);
                let ratio = self.levels.last().map_or(1.0, |l| l.ratio);
                (last, LONGEST_STEP / ratio)
            }
        }
    }

    /// Reads at `place`, where 0 is the beginning and 1 the end.
    #[inline]
    fn read(&self, level: usize, place: f64) -> f32 {
        let Some(level) = self.levels.get(level) else {
            return 0.0;
        };
        let len = level.samples.len();
        let place = if self.looped { place.fract() } else { place };
        let exact = place * len as f64;
        let index = exact as usize;
        let between = (exact - index as f64) as f32;
        // The sample `offset - 1` places after `index`.
        let at = |offset: usize| {
            let i = if self.looped && index + offset > len {
                index + offset - len
            } else if self.looped && index + offset == 0 {
                len
            } else {
                index + offset
            };
            // One before the beginning of an attack there is nothing.
            let sample = i.checked_sub(1).and_then(|i| level.samples.get(i));
            sample.map_or(0.0, |s| f32::from(*s))
        };
        // A smooth curve through the four samples around.
        let [y0, y1, y2, y3] = [at(0), at(1), at(2), at(3)];
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        (((c3 * between + c2) * between + c1) * between + y1) * level.scale
    }
}

/// Plays a [`NoiseSample`] in one note.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoisePlayer {
    /// 0 to 1.
    place: f64,
    /// Version read in the last block.
    level: Option<usize>,
}

impl NoisePlayer {
    /// Attacks start at the beginning, textures anywhere: chords would otherwise add up to
    /// one loud noise.
    pub fn start(sample: &NoiseSample, random: u32) -> Self {
        let place = if sample.looped {
            f64::from(random) / 4_294_967_296.0
        } else {
            0.0
        };
        Self { place, level: None }
    }

    /// True once an attack is over.
    pub fn is_over(&self) -> bool {
        self.place >= 1.0
    }

    /// Calls `add` with the number and both sides of each of `len` samples. `step` is in
    /// original samples.
    #[inline]
    pub fn render(
        &mut self,
        sample: &NoiseSample,
        step: f32,
        len: usize,
        mut add: impl FnMut(usize, f32, f32),
    ) {
        if self.is_over() {
            return;
        }
        let (level, step) = sample.level(step);
        let step = f64::from(step) / sample.len.max(1) as f64;
        // Another version is faded in, or it would click.
        let old = self.level.replace(level).filter(|l| *l != level);
        let per_sample = 1.0 / len.max(1) as f32;
        for i in 0..len {
            let place = self.place + step * i as f64;
            let read = |place: f64| {
                let new = sample.read(level, place);
                match old {
                    None => new,
                    Some(old) => {
                        let old = sample.read(old, place);
                        old + (new - old) * (i as f32 * per_sample)
                    }
                }
            };
            let left = read(place);
            // Half a loop away the noise is unrelated, which sounds wide. Attacks stay in
            // the middle.
            let right = if sample.looped {
                read(place + 0.5)
            } else {
                left
            };
            add(i, left, right);
        }
        self.place += step * len as f64;
        if sample.looped {
            self.place = self.place.fract();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEN: usize = 1 << 14;

    fn sine(cycles: usize) -> Vec<f32> {
        let step = std::f32::consts::TAU / LEN as f32;
        (0..LEN)
            .map(|i| ((i * cycles % LEN) as f32 * step).sin())
            .collect()
    }

    fn play(sample: &NoiseSample, step: f32, len: usize) -> Vec<f32> {
        let mut player = NoisePlayer::start(sample, 0);
        let mut out = vec![0.0; len];
        for block in out.chunks_mut(32) {
            let len = block.len();
            player.render(sample, step, len, |i, l, _| block[i] = l);
        }
        out
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |p, s| p.max(s.abs()))
    }

    #[test]
    fn a_loop_goes_on_without_a_seam_at_any_pitch() {
        // 100 cycles in 16384 samples.
        let sample = NoiseSample::new(&sine(100), true);
        for step in [0.3, 1.0, 2.0, 3.1, 7.9] {
            let out = play(&sample, step, 3 * LEN);
            let step = std::f64::consts::TAU * 100.0 / LEN as f64 * f64::from(step);
            for (i, s) in out.iter().enumerate() {
                let wanted = (step * i as f64).sin() as f32;
                assert!((s - wanted).abs() < 3.0e-3, "sample {i}: {s}, not {wanted}");
            }
        }
    }

    #[test]
    fn tones_beyond_half_the_sample_rate_disappear_instead_of_folding_back() {
        // 0.15 cycles per stored sample.
        let sample = NoiseSample::new(&sine(LEN * 15 / 100), true);
        let normal = peak(&play(&sample, 2.0, LEN));
        assert!(normal > 0.9, "{normal}");
        for step in [3.6, 5.0, 11.0, 90.0, 1.0e6] {
            let folded = peak(&play(&sample, step, LEN));
            assert!(folded < 1.0e-3, "step {step}: {folded}");
        }
    }

    #[test]
    fn an_attack_plays_once() {
        let sample = NoiseSample::new(&sine(100), false);
        let out = play(&sample, 2.0, LEN);
        assert!(peak(&out[..LEN / 2 - 32]) > 0.9);
        assert_eq!(peak(&out[LEN / 2 + 32..]), 0.0);
    }
}
