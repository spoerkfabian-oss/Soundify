//! Band-limited wavetables.
//!
//! A wavetable is a row of single-cycle waveforms (frames). Every frame is stored several
//! times with fewer and fewer harmonics (mip levels, two per octave). The oscillator picks
//! the richest level whose harmonics all stay below half the sample rate, so high notes do
//! not alias.

use std::sync::Arc;

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner};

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
    /// All frames one after the other, each with guards: its last sample again in front of
    /// it and its first two behind it. So reading needs no wrap-around.
    samples: Vec<f32>,
    /// Largest change per cycle of every frame, and of all of them.
    steepness: Vec<f32>,
    steepest: f32,
}

impl Level {
    fn frame(&self, index: usize) -> &[f32] {
        let len = 1 << self.len_bits;
        let start = index * stride(len) + GUARD_BEFORE;
        self.samples.get(start..start + len).unwrap_or(&[])
    }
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
        Self::build(name, frames, true)
    }

    fn build(name: &str, frames: &[Spectrum], same_loudness: bool) -> Self {
        let silent = [Spectrum::new()];
        let frames = if frames.is_empty() { &silent } else { frames };
        let mut table = Self::silent(name, frames.len());
        let mut writer = LevelWriter::new();
        for (i, frame) in frames.iter().enumerate() {
            let mut bins = bins_of(frame);
            writer.write(&bins, &mut table, i);
            if !same_loudness {
                continue;
            }
            // All levels of a frame share the gain of the richest one, or the volume would
            // change with the pitch.
            let peak = table.levels[0]
                .frame(i)
                .iter()
                .fold(0.0_f32, |p, s| p.max(s.abs()));
            let gain = if peak > 1.0e-6 { 1.0 / peak } else { 0.0 };
            bins.iter_mut().for_each(|b| *b *= gain);
            writer.write(&bins, &mut table, i);
        }
        table
    }

    /// A table of silent frames, to be filled by a [`LevelWriter`].
    pub(crate) fn silent(name: &str, frame_count: usize) -> Self {
        let frame_count = frame_count.max(1);
        let levels = level_harmonics()
            .into_iter()
            .map(|harmonics| {
                let len = level_len(harmonics);
                Level {
                    harmonics,
                    len_bits: len.trailing_zeros(),
                    samples: vec![0.0; stride(len) * frame_count],
                    steepness: vec![0.0; frame_count],
                    steepest: 0.0,
                }
            })
            .collect();
        Self {
            name: name.to_owned(),
            frame_count,
            levels,
        }
    }

    /// Builds a table from single-cycle waveforms of any length. A constant offset (DC) is
    /// removed. Same limits as [`Wavetable::from_spectra`].
    pub fn from_cycles(name: &str, cycles: &[Vec<f32>]) -> Self {
        Self::from_spectra(name, &spectra_of(cycles))
    }

    /// Like [`Wavetable::from_cycles`], but every cycle keeps its level.
    pub fn from_cycles_as_loud(name: &str, cycles: &[Vec<f32>]) -> Self {
        Self::build(name, &spectra_of(cycles), false)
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
    /// pitch that never moves. Otherwise use a [`Reader`].
    #[inline]
    pub(crate) fn view(&self, cycles_per_sample: f32) -> TableView<'_> {
        self.view_level(self.level(cycles_per_sample))
    }

    /// Number of the level that [`Wavetable::view`] picks.
    #[inline]
    pub(crate) fn level(&self, cycles_per_sample: f32) -> usize {
        self.first_level(|l| l.harmonics as f32 * cycles_per_sample < 0.5)
    }

    /// Number of the richest level that does not alias at this pitch and changes by at most
    /// `fastest` per sample.
    pub(crate) fn level_for_speed(&self, cycles_per_sample: f32, fastest: f32) -> usize {
        self.first_level(|l| {
            l.harmonics as f32 * cycles_per_sample < 0.5
                && l.steepest * cycles_per_sample <= fastest
        })
    }

    fn first_level(&self, fits: impl Fn(&Level) -> bool) -> usize {
        let last = self.levels.len().saturating_sub(1);
        self.levels.iter().position(fits).unwrap_or(last)
    }

    /// Largest change per cycle in a level.
    pub(crate) fn steepness(&self, level: usize) -> f32 {
        self.levels.get(level).map_or(0.0, |l| l.steepest)
    }

    /// A level by its number.
    #[inline]
    pub(crate) fn view_level(&self, level: usize) -> TableView<'_> {
        match self.levels.get(level) {
            Some(l) => TableView {
                samples: &l.samples,
                len_bits: l.len_bits,
                last_frame: self.frame_count - 1,
            },
            // Tables always have levels; an empty view reads as silence.
            None => TableView {
                samples: &[],
                len_bits: 1,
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

/// The harmonics of one cycle of any length, at most 1024 and without the constant offset.
pub fn spectrum_of(cycle: &[f32]) -> Spectrum {
    analyse(&mut RealFftPlanner::new(), cycle)
}

fn spectra_of(cycles: &[Vec<f32>]) -> Vec<Spectrum> {
    let mut planner = RealFftPlanner::new();
    cycles.iter().map(|c| analyse(&mut planner, c)).collect()
}

fn analyse(planner: &mut RealFftPlanner<f32>, cycle: &[f32]) -> Spectrum {
    if cycle.is_empty() {
        return Spectrum::new();
    }
    let fft = planner.plan_fft_forward(cycle.len());
    let mut input = cycle.to_vec();
    let mut bins = fft.make_output_vec();
    fft.process(&mut input, &mut bins)
        .expect("the buffers were made for this transform");
    let scale = 2.0 / cycle.len() as f32;
    bins.iter()
        .skip(1)
        .take(MAX_HARMONICS)
        .map(|b| (-b.im * scale, b.re * scale))
        .collect()
}

/// One cycle of `len` samples with these harmonics; those that `len` samples cannot hold are
/// left out.
pub fn cycle_of(spectrum: &[(f32, f32)], len: usize) -> Vec<f32> {
    if len == 0 {
        return Vec::new();
    }
    let transform = RealFftPlanner::<f32>::new().plan_fft_inverse(len);
    let mut bins = transform.make_input_vec();
    // The one at half the sample rate has no sine part and stays empty.
    let usable = len.div_ceil(2);
    for (bin, harmonic) in bins.iter_mut().take(usable).zip(bins_of(spectrum)) {
        *bin = harmonic;
    }
    let mut out = transform.make_output_vec();
    transform
        .process(&mut bins, &mut out)
        .expect("the buffers were made for this transform");
    out
}

/// Harmonics as the transforms want them; entry 0 is the constant offset.
fn bins_of(spectrum: &[(f32, f32)]) -> Vec<Complex32> {
    std::iter::once(Complex32::default())
        .chain(
            spectrum
                .iter()
                .map(|&(sine, cosine)| Complex32::new(cosine * 0.5, -sine * 0.5)),
        )
        .collect()
}

/// Writes frames into tables. Creating it allocates; writing is real-time safe.
#[derive(Clone)]
pub(crate) struct LevelWriter {
    /// One transform per level.
    transforms: Vec<Arc<dyn ComplexToReal<f32>>>,
    bins: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl LevelWriter {
    pub fn new() -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let transforms: Vec<_> = level_harmonics()
            .into_iter()
            .map(|h| planner.plan_fft_inverse(level_len(h)))
            .collect();
        let scratch = transforms.iter().map(|t| t.get_scratch_len()).max();
        Self {
            transforms,
            bins: vec![Complex32::default(); MAX_LEVEL_LEN / 2 + 1],
            scratch: vec![Complex32::default(); scratch.unwrap_or(0)],
        }
    }

    /// Writes one frame in all levels. Entry `k` of `spectrum` is harmonic `k`; entry 0 (a
    /// constant offset) and harmonics above the 1024th are left out.
    pub fn write(&mut self, spectrum: &[Complex32], table: &mut Wavetable, frame: usize) {
        for (level, transform) in table.levels.iter_mut().zip(&self.transforms) {
            let len = 1_usize << level.len_bits;
            let (Some(guarded), Some(steepness)) = (
                level
                    .samples
                    .get_mut(frame * stride(len)..(frame + 1) * stride(len)),
                level.steepness.get_mut(frame),
            ) else {
                return;
            };
            let out = &mut guarded[GUARD_BEFORE..GUARD_BEFORE + len];
            let bins = &mut self.bins[..len / 2 + 1];
            bins.fill(Complex32::default());
            let kept = bins.iter_mut().zip(spectrum).skip(1);
            for (bin, harmonic) in kept.take(level.harmonics) {
                *bin = *harmonic;
            }
            if transform
                .process_with_scratch(bins, out, &mut self.scratch)
                .is_err()
            {
                // Cannot happen, the buffers were made for this transform.
                out.fill(0.0);
            }
            let wrap = out.first().zip(out.last()).map_or(0.0, |(a, b)| a - b);
            *steepness = out
                .windows(2)
                .fold(wrap.abs(), |p, w| p.max((w[1] - w[0]).abs()))
                * len as f32;
            guarded.copy_within(len..len + GUARD_BEFORE, 0);
            guarded.copy_within(GUARD_BEFORE..GUARD_BEFORE + GUARD_AFTER, GUARD_BEFORE + len);
            level.steepest = level.steepness.iter().fold(0.0, |p, s| p.max(*s));
        }
    }
}

/// Repeated samples before and after every frame.
const GUARD_BEFORE: usize = 1;
const GUARD_AFTER: usize = 2;

/// Distance between the starts of two frames of `len` samples.
#[inline]
fn stride(len: usize) -> usize {
    GUARD_BEFORE + len + GUARD_AFTER
}

/// Samples per frame of a level.
fn level_len(harmonics: usize) -> usize {
    (harmonics * OVERSAMPLING)
        .next_power_of_two()
        .clamp(MIN_LEVEL_LEN, MAX_LEVEL_LEN)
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
        let index = (phase >> (32 - self.len_bits)) as usize;
        let between = (phase << self.len_bits) as f32 * (1.0 / 4_294_967_296.0);
        let lower = (frame as usize).min(self.last_frame);
        let upper = (lower + 1).min(self.last_frame);
        let morph = frame - lower as f32;
        // The four samples around the phase lie next to each other, thanks to the guards.
        let around = |frame: usize| {
            let start = frame * stride(len) + index;
            self.samples.get(start..)?.first_chunk::<4>()
        };
        let (Some(a), Some(b)) = (around(lower), around(upper)) else {
            return 0.0;
        };
        let at = |i: usize| a[i] + (b[i] - a[i]) * morph;
        let (y0, y1, y2, y3) = (at(0), at(1), at(2), at(3));
        // Catmull-Rom spline.
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * between + c2) * between + c1) * between + y1
    }
}

/// Neighbouring samples that are computed together: processors do that in one go.
pub(crate) const LANES: usize = 4;

/// Two frames of a view, ready to be read as long as the position stays between them.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Between<'a> {
    lower: &'a [f32],
    upper: &'a [f32],
    len_bits: u32,
    /// Number of the lower frame.
    pub frame: f32,
}

impl<'a> TableView<'a> {
    /// The frames around fractional frame numbers. None if there is another one between them.
    pub fn between(&self, from: f32, to: f32) -> Option<Between<'a>> {
        let lower = (from.min(to) as usize).min(self.last_frame);
        let upper = (lower + 1).min(self.last_frame);
        if from.max(to) > upper as f32 {
            return None;
        }
        let stride = stride(1 << self.len_bits);
        let frame = |i: usize| self.samples.get(i * stride..(i + 1) * stride);
        Some(Between {
            lower: frame(lower)?,
            upper: frame(upper)?,
            len_bits: self.len_bits,
            frame: lower as f32,
        })
    }
}

impl Between<'_> {
    /// Like [`TableView::read`], for several samples. `morphs` says how far each one is on the
    /// way to the upper frame. Without `MORPH` only the lower one is read.
    #[inline(always)]
    pub fn read<const MORPH: bool>(
        &self,
        phases: [u32; LANES],
        morphs: [f32; LANES],
    ) -> [f32; LANES] {
        // The four samples around every phase.
        let mut around = [[0.0_f32; 4]; LANES];
        for ((around, phase), morph) in around.iter_mut().zip(phases).zip(morphs) {
            let index = (phase >> (32 - self.len_bits)) as usize;
            let near = |frame: &[f32]| frame.get(index..)?.first_chunk::<4>().copied();
            let Some(a) = near(self.lower) else {
                continue;
            };
            *around = a;
            if MORPH {
                let b = near(self.upper).unwrap_or(a);
                *around = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * morph);
            }
        }
        let [a, b, c, d] = around;
        let [y0, y1, y2, y3]: [[f32; LANES]; 4] = std::array::from_fn(|i| [a[i], b[i], c[i], d[i]]);
        std::array::from_fn(|i| {
            // Signed numbers convert faster; the lost bit is far below what `f32` holds.
            let between = ((phases[i] << self.len_bits) >> 1) as i32 as f32;
            let between = between * (1.0 / 2_147_483_648.0);
            // Catmull-Rom spline.
            let c1 = 0.5 * (y2[i] - y0[i]);
            let c2 = y0[i] - 2.5 * y1[i] + 2.0 * y2[i] - 0.5 * y3[i];
            let c3 = 0.5 * (y3[i] - y0[i]) + 1.5 * (y1[i] - y2[i]);
            ((c3 * between + c2) * between + c1) * between + y1[i]
        })
    }
}

/// Reads a table while it changes from one mip level to another. Changing at once would
/// click.
pub(crate) struct Reader<'a> {
    old: Option<TableView<'a>>,
    /// The level that is read from now on.
    pub new: TableView<'a>,
}

impl<'a> Reader<'a> {
    /// `last` is the level read before, if any; it is replaced by `level`.
    #[inline]
    pub fn new(table: &'a Wavetable, last: &mut Option<usize>, level: usize) -> Self {
        let old = last.replace(level).filter(|l| *l != level);
        Self {
            old: old.map(|l| table.view_level(l)),
            new: table.view_level(level),
        }
    }

    /// True while two levels are read.
    #[inline]
    pub fn is_changing(&self) -> bool {
        self.old.is_some()
    }

    /// Like [`TableView::read`]. `progress` goes from 0 (old level) to 1 (new level).
    #[inline]
    pub fn read(&self, phase: u32, frame: f32, progress: f32) -> f32 {
        let new = self.new.read(phase, frame);
        match &self.old {
            None => new,
            Some(old) => {
                let old = old.read(phase, frame);
                old + (new - old) * progress
            }
        }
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
    fn samples_read_together_are_the_same_as_one_by_one() {
        let frame = |n: usize| (0..200).map(|k| (0.3 / (k + n) as f32, 0.1)).collect();
        let table = Wavetable::from_spectra("t", &[frame(1), frame(5), frame(9)]);
        for level in [0, 3, 9] {
            let view = table.view_level(level);
            for (from, to) in [(0.0, 0.0), (1.0, 1.0), (0.2, 0.9), (2.0, 1.3), (2.0, 2.0)] {
                let frames = view.between(from, to).unwrap();
                for start in (0..64_u32).map(|i| i.wrapping_mul(0x0765_4321)) {
                    let phases = [0, 1, 2, 3].map(|i| start.wrapping_add(i * 0x3FFF_FFF1));
                    let place = [0.0, 0.25, 0.5, 1.0].map(|t| from + (to - from) * t);
                    let sound = if from == to && from.fract() == 0.0 && from < 2.0 {
                        frames.read::<false>(phases, [0.0; LANES])
                    } else {
                        frames.read::<true>(phases, place.map(|p| p - frames.frame))
                    };
                    for i in 0..LANES {
                        let alone = view.read(phases[i], place[i]);
                        assert!((sound[i] - alone).abs() < 1.0e-4, "{} {alone}", sound[i]);
                    }
                }
            }
            assert!(
                view.between(0.5, 1.5).is_none(),
                "another frame between them"
            );
        }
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
    fn harmonics_turn_back_into_the_same_cycle() {
        let spectrum = vec![(0.5, 0.0), (0.0, -0.25), (0.1, 0.2)];
        for len in [7, 64, 2048] {
            let back = spectrum_of(&super::cycle_of(&spectrum, len));
            for (a, b) in spectrum.iter().zip(&back) {
                assert!((a.0 - b.0).abs() < 1.0e-5 && (a.1 - b.1).abs() < 1.0e-5);
            }
        }
        assert!(super::cycle_of(&spectrum, 0).is_empty());
    }

    #[test]
    fn cycles_can_keep_their_level() {
        let sine = |level: f32| super::cycle_of(&[(level, 0.0)], 256);
        let t = Wavetable::from_cycles_as_loud("t", &[sine(1.0), sine(0.25)]);
        assert!((cycle_of(&t, 0.0)[128] - 1.0).abs() < 1.0e-3);
        assert!((cycle_of(&t, 1.0)[128] - 0.25).abs() < 1.0e-3);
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
