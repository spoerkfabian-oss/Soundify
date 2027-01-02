//! A wavetable made by the user: imported, drawn or built from harmonics. Every edit gives a
//! new table, so undo is keeping the old one.

use base64::prelude::{Engine as _, BASE64_STANDARD};
use soundify_dsp::{cycle_of, spectrum_of, Wavetable};

/// Samples of every frame. Common among synthesizers, so files can be exchanged.
pub const FRAME_LEN: usize = 2048;
/// Most frames of a table, as many as the built-in ones have.
pub const MAX_FRAMES: usize = 64;

/// Longest name in characters.
pub(crate) const MAX_NAME: usize = 60;
/// Samples are saved as 16-bit numbers.
pub(crate) const FULL_SCALE: f32 = 32_767.0;
/// Number of the format that [`OwnTable::to_text`] writes.
const FORMAT: u64 = 1;

/// Why a saved wavetable or recording cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LoadError {
    /// Broken or something else.
    #[error("the saved sound is damaged")]
    Damaged,
    /// Written by a newer version.
    #[error("the saved sound needs a newer version of Soundify")]
    TooNew,
}

/// Single-cycle waveforms with a name: 1 to [`MAX_FRAMES`] frames of [`FRAME_LEN`] samples
/// from -1 to 1.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnTable {
    name: String,
    frames: Vec<Vec<f32>>,
}

impl OwnTable {
    /// A table from finished frames. Frames of another length are stretched to
    /// [`FRAME_LEN`]; if there are too many, evenly spread ones are kept; without any, the
    /// table is one silent frame. The level is only reduced, and only if it is too high.
    pub fn new(name: &str, frames: &[Vec<f32>]) -> Self {
        let kept = frames.len().clamp(1, MAX_FRAMES);
        let frames = (0..kept)
            .map(|i| {
                let from = i * (frames.len().max(1) - 1) / (kept - 1).max(1);
                frames.get(from).map_or(vec![0.0; FRAME_LEN], |f| fit(f))
            })
            .collect();
        let mut table = Self {
            name: name.chars().take(MAX_NAME).collect(),
            frames,
        };
        let peak = table.frames.iter().map(|f| peak(f)).fold(0.0, f32::max);
        if peak > 1.0 {
            table.scale(1.0 / peak);
        }
        table
    }

    /// Cuts a recording into cycles of `cycle_len` samples; an incomplete last one is left
    /// out, unless it is the only one. Every cycle loses its constant offset, and the loudest
    /// sample is brought to full level.
    pub fn from_recording(name: &str, samples: &[f32], cycle_len: usize) -> Self {
        let cycle_len = cycle_len.max(1);
        let cycles = (samples.len() / cycle_len).max(1);
        let kept = cycles.min(MAX_FRAMES);
        // Only the kept ones: a long recording can have very many.
        let frames: Vec<Vec<f32>> = (0..kept)
            .map(|i| {
                let start = i * (cycles - 1) / (kept - 1).max(1) * cycle_len;
                let end = (start + cycle_len).min(samples.len());
                centred(&fit(samples.get(start..end).unwrap_or(&[])))
            })
            .collect();
        let mut table = Self::new(name, &frames);
        let peak = table.frames.iter().map(|f| peak(f)).fold(0.0, f32::max);
        if peak > 1.0e-6 {
            table.scale(1.0 / peak);
        }
        table
    }

    fn scale(&mut self, gain: f32) {
        self.frames
            .iter_mut()
            .flatten()
            .for_each(|s| *s = (*s * gain).clamp(-1.0, 1.0));
    }

    /// Display name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// All frames.
    pub fn frames(&self) -> &[Vec<f32>] {
        &self.frames
    }

    /// The table with one frame replaced. A frame that does not exist changes nothing.
    pub fn with_frame(&self, index: usize, cycle: &[f32]) -> Self {
        let mut table = self.clone();
        if let Some(frame) = table.frames.get_mut(index) {
            *frame = fit(cycle);
            let peak = peak(frame);
            if peak > 1.0 {
                frame.iter_mut().for_each(|s| *s /= peak);
            }
        }
        table
    }

    /// The table with a copy of a frame behind it. A full table stays as it is.
    pub fn with_copy_of(&self, index: usize) -> Self {
        let mut table = self.clone();
        if let Some(frame) = self.frames.get(index) {
            if self.frames.len() < MAX_FRAMES {
                table.frames.insert(index + 1, frame.clone());
            }
        }
        table
    }

    /// The table without a frame. The last one stays.
    pub fn without(&self, index: usize) -> Self {
        let mut table = self.clone();
        if index < table.frames.len() && table.frames.len() > 1 {
            table.frames.remove(index);
        }
        table
    }

    /// Makes the table playable. Slow and allocates. Playing leaves out the constant offset;
    /// a frame that would get louder than full level without it is turned down.
    pub fn build(&self) -> Wavetable {
        let frames: Vec<_> = self
            .frames
            .iter()
            .map(|frame| {
                let mut frame = centred(frame);
                let peak = peak(&frame);
                if peak > 1.0 {
                    frame.iter_mut().for_each(|s| *s /= peak);
                }
                frame
            })
            .collect();
        Wavetable::from_cycles_as_loud(&self.name, &frames)
    }

    /// Text for DAW projects and presets.
    pub fn to_text(&self) -> String {
        let bytes: Vec<u8> = self
            .frames
            .iter()
            .flatten()
            .flat_map(|s| ((s * FULL_SCALE).round() as i16).to_le_bytes())
            .collect();
        serde_json::json!({
            "format": FORMAT,
            "name": self.name,
            "frame_len": FRAME_LEN,
            "samples": BASE64_STANDARD.encode(bytes),
        })
        .to_string()
    }

    /// Reads what [`OwnTable::to_text`] wrote.
    pub fn from_text(text: &str) -> Result<Self, LoadError> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|_| LoadError::Damaged)?;
        let format = value["format"].as_u64().ok_or(LoadError::Damaged)?;
        if format > FORMAT {
            return Err(LoadError::TooNew);
        }
        let (name, samples) = value["name"]
            .as_str()
            .zip(value["samples"].as_str())
            .ok_or(LoadError::Damaged)?;
        // Four letters hold three bytes, a sample has two.
        if samples.len() > (MAX_FRAMES * FRAME_LEN * 2).div_ceil(3) * 4 {
            return Err(LoadError::Damaged);
        }
        let bytes = BASE64_STANDARD
            .decode(samples)
            .map_err(|_| LoadError::Damaged)?;
        let frame_bytes = FRAME_LEN * 2;
        let fits = value["frame_len"].as_u64() == Some(FRAME_LEN as u64)
            && bytes.len() % frame_bytes == 0
            && (1..=MAX_FRAMES).contains(&(bytes.len() / frame_bytes));
        if !fits {
            return Err(LoadError::Damaged);
        }
        let frames: Vec<Vec<f32>> = bytes
            .chunks_exact(frame_bytes)
            .map(|frame| {
                frame
                    .chunks_exact(2)
                    .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / FULL_SCALE)
                    .map(|s| s.max(-1.0))
                    .collect()
            })
            .collect();
        Ok(Self::new(name, &frames))
    }
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |p, s| p.max(s.abs()))
}

/// The cycle without its constant offset.
fn centred(cycle: &[f32]) -> Vec<f32> {
    let offset = cycle.iter().sum::<f32>() / cycle.len().max(1) as f32;
    cycle.iter().map(|s| s - offset).collect()
}

/// A cycle of any length with [`FRAME_LEN`] samples. Broken samples become silence.
fn fit(cycle: &[f32]) -> Vec<f32> {
    // Far beyond any sensible level, but far from overflowing in the calculations.
    let clean = |s: &f32| {
        if s.is_finite() {
            s.clamp(-1.0e6, 1.0e6)
        } else {
            0.0
        }
    };
    let cycle: Vec<f32> = cycle.iter().map(clean).collect();
    if cycle.len() == FRAME_LEN {
        return cycle;
    }
    // Through the harmonics, so stretching adds no false ones.
    cycle_of(&spectrum_of(&cycle), FRAME_LEN)
}

/// Draws a straight line into a cycle. Points are (place in the cycle from 0 to 1, value
/// from -1 to 1); anything outside is moved to the edge.
pub fn draw_line(cycle: &mut [f32], from: (f32, f32), to: (f32, f32)) {
    let (from, to) = if from.0 <= to.0 {
        (from, to)
    } else {
        (to, from)
    };
    let last = cycle.len().saturating_sub(1);
    let index = |x: f32| ((x * cycle.len() as f32) as usize).min(last);
    let (first, end) = (index(from.0), index(to.0));
    let steps = (end - first).max(1) as f32;
    for (i, s) in cycle.iter_mut().enumerate().take(end + 1).skip(first) {
        let progress = (i - first) as f32 / steps;
        *s = (from.1 + (to.1 - from.1) * progress).clamp(-1.0, 1.0);
    }
}

/// Gives harmonic `index` (0 is the fundamental) a level. It keeps its phase; one that was
/// silent becomes a sine.
pub fn set_harmonic(spectrum: &mut [(f32, f32)], index: usize, level: f32) {
    let Some((sine, cosine)) = spectrum.get_mut(index) else {
        return;
    };
    let old = sine.hypot(*cosine);
    (*sine, *cosine) = if old > 1.0e-6 {
        (*sine / old * level, *cosine / old * level)
    } else {
        (level, 0.0)
    };
}

/// Rounds off the corners of a cycle.
pub fn smooth(cycle: &[f32]) -> Vec<f32> {
    /// Samples to each side that a sample is averaged with.
    const REACH: usize = 24;
    let len = cycle.len();
    (0..len)
        .map(|i| {
            let around = (0..=2 * REACH).map(|k| cycle[(i + k + len * REACH - REACH) % len]);
            around.sum::<f32>() / (2 * REACH + 1) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(len: usize, level: f32) -> Vec<f32> {
        cycle_of(&[(level, 0.0)], len)
    }

    #[test]
    fn a_single_cycle_of_any_length_keeps_its_shape() {
        for len in [100, 600, 601, 2048, 5000] {
            let t = OwnTable::from_recording("a", &sine(len, 0.2), len);
            assert_eq!(t.frames().len(), 1);
            for (a, b) in t.frames()[0].iter().zip(sine(FRAME_LEN, 1.0)) {
                assert!((a - b).abs() < 2.0e-3, "length {len}: {a} instead of {b}");
            }
        }
    }

    #[test]
    fn a_recording_is_cut_into_cycles_that_keep_their_levels() {
        let mut samples = sine(300, 0.5);
        samples.extend(sine(300, 0.25));
        samples.extend([0.9; 299]);
        let t = OwnTable::from_recording("a", &samples, 300);
        assert_eq!(t.frames().len(), 2);
        assert!((peak(&t.frames()[0]) - 1.0).abs() < 1.0e-3);
        assert!((peak(&t.frames()[1]) - 0.5).abs() < 1.0e-3);
    }

    #[test]
    fn of_too_many_cycles_the_first_the_last_and_even_ones_between_stay() {
        let samples: Vec<f32> = (0..256)
            .flat_map(|i| sine(FRAME_LEN, i as f32 / 255.0))
            .collect();
        let t = OwnTable::from_recording("a", &samples, FRAME_LEN);
        assert_eq!(t.frames().len(), MAX_FRAMES);
        assert_eq!(peak(&t.frames()[0]), 0.0);
        assert!((peak(&t.frames()[MAX_FRAMES - 1]) - 1.0).abs() < 1.0e-3);
        let steps = t.frames().windows(2).map(|w| peak(&w[1]) - peak(&w[0]));
        assert!(steps.fold(1.0, f32::min) > 0.01);
    }

    #[test]
    fn a_constant_offset_does_not_make_a_table_louder() {
        let mut pulse = vec![-1.0; FRAME_LEN];
        pulse[..16].fill(1.0);
        let loudest = |t: OwnTable| {
            let mut out = vec![0.0; FRAME_LEN];
            t.build().draw_cycle(0.0, &mut out);
            peak(&out)
        };
        // Cutting off the highest harmonics makes edges ring a little.
        let drawn = loudest(OwnTable::new("a", std::slice::from_ref(&pulse)));
        assert!((0.9..1.2).contains(&drawn), "{drawn}");
        let quiet: Vec<f32> = pulse.iter().map(|s| 0.5 + 0.1 * s).collect();
        let imported = loudest(OwnTable::from_recording("a", &quiet, FRAME_LEN));
        assert!((0.9..1.2).contains(&imported), "{imported}");
    }

    #[test]
    fn nonsense_samples_give_a_harmless_table() {
        for samples in [
            vec![],
            vec![f32::NAN; 10],
            vec![f32::INFINITY, -1.0e38, 1.0e38],
            vec![0.0; 5000],
        ] {
            for cycle_len in [0, 1, 3, 2048, usize::MAX] {
                let t = OwnTable::from_recording("a", &samples, cycle_len);
                assert!(!t.frames().is_empty());
                assert!(t.frames().iter().flatten().all(|s| s.abs() <= 1.0));
                let mut out = [0.0; 64];
                t.build().draw_cycle(0.5, &mut out);
                assert!(out.iter().all(|s| s.is_finite()));
            }
        }
    }

    #[test]
    fn a_table_survives_saving_exactly() {
        let t = OwnTable::new(
            "Wörter \"x\"",
            &[sine(FRAME_LEN, 1.0), sine(FRAME_LEN, 0.3)],
        );
        let once = OwnTable::from_text(&t.to_text()).unwrap();
        assert_eq!(once.name(), t.name());
        for (a, b) in t
            .frames()
            .iter()
            .flatten()
            .zip(once.frames().iter().flatten())
        {
            assert!((a - b).abs() < 2.0e-5);
        }
        assert_eq!(OwnTable::from_text(&once.to_text()).unwrap(), once);
    }

    #[test]
    fn damaged_texts_are_refused() {
        let good = OwnTable::new("a", &[sine(FRAME_LEN, 1.0)]).to_text();
        assert_eq!(
            OwnTable::from_text(&good.replace("\"format\":1", "\"format\":2")),
            Err(LoadError::TooNew)
        );
        for bad in [
            String::new(),
            "[]".into(),
            "{}".into(),
            good[..good.len() / 2].to_owned(),
            good.replace("2048", "0"),
            r#"{"format":1,"name":"a","frame_len":2048,"samples":""}"#.into(),
            r#"{"format":1,"name":"a","frame_len":2048,"samples":"AAAA"}"#.into(),
        ] {
            assert_eq!(
                OwnTable::from_text(&bad),
                Err(LoadError::Damaged),
                "{bad:.80}"
            );
        }
    }

    #[test]
    fn frames_can_be_changed_copied_and_removed() {
        let t = OwnTable::new("a", &[sine(FRAME_LEN, 1.0)]);
        let two = t.with_copy_of(0).with_frame(1, &[3.0; FRAME_LEN]);
        assert_eq!(two.frames()[0], t.frames()[0]);
        assert_eq!(
            two.frames()[1],
            vec![1.0; FRAME_LEN],
            "too loud is turned down"
        );
        assert_eq!(two.without(1), t);
        // What does not exist or is not possible changes nothing.
        assert_eq!(t.without(0), t);
        assert_eq!(t.without(5), t);
        assert_eq!(t.with_copy_of(5), t);
        assert_eq!(t.with_frame(5, &[]), t);
        let full = (0..100).fold(t, |t, _| t.with_copy_of(0));
        assert_eq!(full.frames().len(), MAX_FRAMES);
    }

    #[test]
    fn lines_are_drawn_in_both_directions_and_stay_inside() {
        let mut a = [0.0; 11];
        draw_line(&mut a, (0.0, 0.0), (1.0, 1.0));
        assert!((a[5] - 0.5).abs() < 1.0e-6 && a[10] == 1.0);
        let mut b = [0.0; 11];
        draw_line(&mut b, (1.0, 1.0), (0.0, 0.0));
        assert_eq!(a, b);
        draw_line(&mut b, (-4.0, -9.0), (9.0, -9.0));
        assert_eq!(b, [-1.0; 11]);
        draw_line(&mut b, (0.5, 0.7), (0.5, 0.7));
        assert_eq!(b.iter().filter(|s| **s == 0.7).count(), 1);
        draw_line(&mut [], (0.0, 0.0), (1.0, 0.0));
    }

    #[test]
    fn a_harmonic_keeps_its_phase_when_its_level_changes() {
        let mut s = vec![(3.0, -4.0), (0.0, 0.0)];
        set_harmonic(&mut s, 0, 1.0);
        assert!((s[0].0 - 0.6).abs() < 1.0e-6 && (s[0].1 + 0.8).abs() < 1.0e-6);
        set_harmonic(&mut s, 1, 0.5);
        assert_eq!(s[1], (0.5, 0.0));
        set_harmonic(&mut s, 2, 1.0);
    }

    #[test]
    fn smoothing_makes_edges_softer() {
        let square: Vec<f32> = (0..FRAME_LEN)
            .map(|i| if i < FRAME_LEN / 2 { 1.0 } else { -1.0 })
            .collect();
        let soft = smooth(&square);
        assert!((0..FRAME_LEN).all(|i| (soft[i] - soft[(i + 1) % FRAME_LEN]).abs() < 0.05));
        assert_eq!(soft[500], 1.0);
        assert!(smooth(&[]).is_empty());
    }
}
