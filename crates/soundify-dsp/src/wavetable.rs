//! Band-limited wavetables.
//!
//! A wavetable is a row of single-cycle waveforms (frames). Every frame is stored several
//! times with fewer and fewer harmonics (mip levels, two per octave). The oscillator picks
//! the richest level whose harmonics all stay below half the sample rate, so high notes do
//! not alias.

use realfft::num_complex::Complex32;
use realfft::RealFftPlanner;

/// Harmonics of the richest level. Enough for all audible harmonics down to 23 Hz at 48 kHz.
const MAX_HARMONICS: usize = 1024;
/// Stored samples per harmonic. Reading between samples adds faint false harmonics that can
/// alias; measured on a saw, 4 samples keep them only 54 dB down, 8 samples 75 dB.
const OVERSAMPLING: usize = 8;
/// Short frames save next to no memory but make high notes less clean.
const MIN_LEVEL_LEN: usize = 512;
/// The top harmonics of the richest levels are so faint that longer frames gain nothing.
const MAX_LEVEL_LEN: usize = 4096;

/// Harmonics of one cycle: entry `k` is harmonic `k + 1` as (sine part, cosine part).
pub type Spectrum = Vec<(f32, f32)>;

/// One mip level: all frames with at most `harmonics` harmonics.
#[derive(Debug, Clone)]
struct Level {
    harmonics: usize,
    /// Frame length is `1 << len_bits`.
    len_bits: u32,
    /// All frames one after the other.
    samples: Vec<f32>,
}

/// A named row of waveforms, ready for playback at any pitch.
#[derive(Debug, Clone)]
pub struct Wavetable {
    name: String,
    frame_count: usize,
    levels: Vec<Level>,
}

impl Wavetable {
    /// Builds a table from the harmonics of its frames. Every frame is scaled to a peak of 1;
    /// harmonics above the 1024th are left out. No frames give a table with one silent frame.
    ///
    /// Allocates and is slow: never call it on the audio thread.
    pub fn from_spectra(name: &str, frames: &[Spectrum]) -> Self {
        let silent = [Spectrum::new()];
        let frames = if frames.is_empty() { &silent } else { frames };
        let mut planner = RealFftPlanner::<f32>::new();
        let mut gains: Vec<f32> = Vec::new();
        let mut levels = Vec::new();
        for harmonics in level_harmonics() {
            let len = (harmonics * OVERSAMPLING)
                .next_power_of_two()
                .clamp(MIN_LEVEL_LEN, MAX_LEVEL_LEN);
            let ifft = planner.plan_fft_inverse(len);
            let mut bins = ifft.make_input_vec();
            let mut cycle = ifft.make_output_vec();
            let mut samples = Vec::with_capacity(len * frames.len());
            for (i, frame) in frames.iter().enumerate() {
                bins.fill(Complex32::default());
                for (bin, &(sine, cosine)) in
                    bins.iter_mut().skip(1).zip(frame.iter()).take(harmonics)
                {
                    *bin = Complex32::new(cosine * 0.5, -sine * 0.5);
                }
                ifft.process(&mut bins, &mut cycle)
                    .expect("the buffers were made for this transform");
                // All levels of a frame share the gain of the richest one, or the volume
                // would change with the pitch.
                if gains.len() == i {
                    let peak = cycle.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
                    gains.push(if peak > 1.0e-6 { 1.0 / peak } else { 0.0 });
                }
                let gain = gains[i];
                samples.extend(cycle.iter().map(|s| s * gain));
            }
            levels.push(Level {
                harmonics,
                len_bits: len.trailing_zeros(),
                samples,
            });
        }
        Self {
            name: name.to_owned(),
            frame_count: frames.len(),
            levels,
        }
    }

    /// Builds a table from single-cycle waveforms of any length. A constant offset (DC) is
    /// removed. Same limits as [`Wavetable::from_spectra`].
    pub fn from_cycles(name: &str, cycles: &[Vec<f32>]) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let spectra: Vec<Spectrum> = cycles
            .iter()
            .map(|cycle| {
                if cycle.is_empty() {
                    return Spectrum::new();
                }
                let fft = planner.plan_fft_forward(cycle.len());
                let mut input = cycle.clone();
                let mut bins = fft.make_output_vec();
                fft.process(&mut input, &mut bins)
                    .expect("the buffers were made for this transform");
                let scale = 2.0 / cycle.len() as f32;
                bins.iter()
                    .skip(1)
                    .take(MAX_HARMONICS)
                    .map(|b| (-b.im * scale, b.re * scale))
                    .collect()
            })
            .collect();
        Self::from_spectra(name, &spectra)
    }

    /// Display name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Number of frames, at least 1.
    pub fn frame_count(&self) -> usize {
        self.frame_count
    }

    /// The richest view of the table without harmonics above half the sample rate, for a
    /// note that advances `cycles_per_sample`.
    #[inline]
    pub(crate) fn view(&self, cycles_per_sample: f32) -> TableView<'_> {
        let fits = |l: &&Level| l.harmonics as f32 * cycles_per_sample < 0.5;
        let level = self.levels.iter().find(fits).or(self.levels.last());
        match level {
            Some(l) => TableView {
                samples: &l.samples,
                len_bits: l.len_bits,
                last_frame: self.frame_count - 1,
            },
            // Tables always have levels; an empty view reads as silence.
            None => TableView {
                samples: &[],
                len_bits: 0,
                last_frame: 0,
            },
        }
    }

    /// Fills `out` with one cycle as it sounds at `position` (0 to 1), for display.
    pub fn draw_cycle(&self, position: f32, out: &mut [f32]) {
        let view = self.view(0.0);
        let step = 1.0 / out.len().max(1) as f64;
        for (i, o) in out.iter_mut().enumerate() {
            let phase = (i as f64 * step * 4_294_967_296.0) as u32;
            *o = view.read(phase, view.frame_position(position));
        }
    }
}

/// Harmonic counts of the mip levels, richest first: two levels per octave.
fn level_harmonics() -> Vec<usize> {
    let mut out = Vec::new();
    let mut octave = MAX_HARMONICS;
    while octave >= 1 {
        out.push(octave);
        let between = (octave as f32 * std::f32::consts::FRAC_1_SQRT_2) as usize;
        if between > octave / 2 {
            out.push(between);
        }
        octave /= 2;
    }
    out
}

/// One mip level, ready to be read sample by sample.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TableView<'a> {
    samples: &'a [f32],
    len_bits: u32,
    last_frame: usize,
}

impl TableView<'_> {
    /// Converts a position from 0 to 1 to a (fractional) frame number.
    #[inline]
    pub fn frame_position(&self, position: f32) -> f32 {
        position.clamp(0.0, 1.0) * self.last_frame as f32
    }

    /// The table's value at `phase` (the whole `u32` range is one cycle) and the fractional
    /// frame number `frame`. Blends linearly between frames and with a cubic curve between
    /// samples.
    #[inline]
    pub fn read(&self, phase: u32, frame: f32) -> f32 {
        let len = 1_usize << self.len_bits;
        let mask = len - 1;
        let index = (phase >> (32 - self.len_bits)) as usize;
        let between = (phase << self.len_bits) as f32 * (1.0 / 4_294_967_296.0);
        let lower = (frame as usize).min(self.last_frame);
        let upper = (lower + 1).min(self.last_frame);
        let morph = frame - lower as f32;
        let (Some(a), Some(b)) = (
            self.samples.get(lower * len..(lower + 1) * len),
            self.samples.get(upper * len..(upper + 1) * len),
        ) else {
            return 0.0;
        };
        // `& mask` keeps every index inside the frame, so these cannot panic.
        let at = |i: usize| {
            let i = i & mask;
            a[i] + (b[i] - a[i]) * morph
        };
        let (y0, y1, y2, y3) = (
            at(index.wrapping_sub(1)),
            at(index),
            at(index + 1),
            at(index + 2),
        );
        // Catmull-Rom spline.
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * between + c2) * between + c1) * between + y1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cycle_of(table: &Wavetable, position: f32) -> Vec<f32> {
        let mut out = vec![0.0; 512];
        table.draw_cycle(position, &mut out);
        out
    }

    #[test]
    fn a_sine_spectrum_gives_a_sine() {
        let t = Wavetable::from_spectra("t", &[vec![(0.3, 0.0)]]);
        for (i, s) in cycle_of(&t, 0.0).iter().enumerate() {
            let want = (i as f32 / 512.0 * std::f32::consts::TAU).sin();
            assert!((s - want).abs() < 1.0e-3, "{i}: {s} instead of {want}");
        }
    }

    #[test]
    fn a_waveform_survives_the_way_through_its_spectrum() {
        // Odd length, sine and cosine parts, and an offset that must disappear.
        let wave: Vec<f32> = (0..601)
            .map(|i| {
                let p = i as f32 / 601.0 * std::f32::consts::TAU;
                0.5 + p.sin() + 0.4 * (3.0 * p).cos()
            })
            .collect();
        let peak = wave.iter().fold(0.0_f32, |m, s| m.max((s - 0.5).abs()));
        let t = Wavetable::from_cycles("t", &[wave]);
        for (i, s) in cycle_of(&t, 0.0).iter().enumerate() {
            let p = i as f32 / 512.0 * std::f32::consts::TAU;
            let want = (p.sin() + 0.4 * (3.0 * p).cos()) / peak;
            assert!((s - want).abs() < 2.0e-3, "{i}: {s} instead of {want}");
        }
    }

    #[test]
    fn the_position_blends_between_frames() {
        let t = Wavetable::from_spectra("t", &[vec![(1.0, 0.0)], vec![(-1.0, 0.0)]]);
        let quarter = cycle_of(&t, 0.25)[128];
        assert!((quarter - 0.5).abs() < 1.0e-3, "{quarter}");
        assert!((cycle_of(&t, 1.0)[128] + 1.0).abs() < 1.0e-3);
        // Out of range is clamped, not wrapped.
        assert_eq!(cycle_of(&t, 7.0), cycle_of(&t, 1.0));
    }

    #[test]
    fn empty_input_is_silent() {
        for t in [
            Wavetable::from_spectra("t", &[]),
            Wavetable::from_cycles("t", &[vec![]]),
            Wavetable::from_cycles("t", &[vec![0.7; 64]]),
        ] {
            assert_eq!(t.frame_count(), 1);
            assert!(cycle_of(&t, 0.5).iter().all(|s| s.abs() < 1.0e-3));
        }
    }

    #[test]
    fn levels_are_at_most_half_an_octave_apart() {
        let h = level_harmonics();
        assert_eq!(h[0], MAX_HARMONICS);
        assert_eq!(h.last(), Some(&1));
        for pair in h.windows(2).filter(|p| p[0] > 8) {
            assert!(pair[1] as f32 >= pair[0] as f32 * 0.68, "{pair:?}");
        }
    }
}
