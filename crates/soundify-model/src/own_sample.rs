//! A recording that an oscillator plays, as it is saved in DAW projects.

use base64::prelude::{Engine as _, BASE64_STANDARD};
use soundify_dsp::{Sample, MAX_SAMPLE_SECONDS};

use crate::own_table::{LoadError, FULL_SCALE, MAX_NAME};

/// Number of the format that [`OwnSample::to_text`] writes.
const FORMAT: u64 = 1;
/// Usual rates lie well inside.
const RATES: std::ops::RangeInclusive<u32> = 1_000..=400_000;

/// A recording with a name, up to [`MAX_SAMPLE_SECONDS`] long. One with equal sides is
/// saved with only one of them.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnSample {
    name: String,
    rate: u32,
    frames: Vec<[f32; 2]>,
}

impl OwnSample {
    /// A recording with `rate` samples per second. The level is only reduced, and only if it
    /// is too high.
    pub fn new(name: &str, rate: u32, mut frames: Vec<[f32; 2]>) -> Self {
        let rate = rate.clamp(*RATES.start(), *RATES.end());
        frames.truncate((MAX_SAMPLE_SECONDS * rate as f32) as usize);
        let sides = || frames.iter().flatten();
        let peak = sides()
            .filter(|s| s.is_finite())
            .fold(1.0_f32, |p, s| p.max(s.abs()));
        for s in frames.iter_mut().flatten() {
            *s = if s.is_finite() { *s / peak } else { 0.0 };
        }
        Self {
            name: name.chars().take(MAX_NAME).collect(),
            rate,
            frames,
        }
    }

    /// Its name.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn frames(&self) -> &[[f32; 2]] {
        &self.frames
    }

    pub(crate) fn rate(&self) -> u32 {
        self.rate
    }

    /// Length in seconds.
    pub fn seconds(&self) -> f32 {
        self.frames.len() as f32 / self.rate as f32
    }

    /// The loudest place in each of `count` equal parts, for drawing.
    pub fn outline(&self, count: usize) -> Vec<f32> {
        let place = |i: usize| i * self.frames.len() / count.max(1);
        (0..count)
            .map(|i| {
                let part = &self.frames[place(i)..place(i + 1)];
                part.iter().flatten().fold(0.0_f32, |p, s| p.max(s.abs()))
            })
            .collect()
    }

    /// The playable form. Slow.
    pub fn build(&self) -> Sample {
        Sample::new(&self.frames, self.rate as f32)
    }

    /// Text for a DAW project.
    pub fn to_text(&self) -> String {
        let channels = if self.frames.iter().all(|[l, r]| l == r) {
            1
        } else {
            2
        };
        let bytes: Vec<u8> = self
            .frames
            .iter()
            .flat_map(|frame| &frame[..channels])
            .flat_map(|s| ((s * FULL_SCALE).round() as i16).to_le_bytes())
            .collect();
        serde_json::json!({
            "format": FORMAT,
            "name": self.name,
            "rate": self.rate,
            "channels": channels,
            "samples": BASE64_STANDARD.encode(bytes),
        })
        .to_string()
    }

    /// Reads what [`OwnSample::to_text`] wrote.
    pub fn from_text(text: &str) -> Result<Self, LoadError> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|_| LoadError::Damaged)?;
        if value["format"].as_u64().ok_or(LoadError::Damaged)? > FORMAT {
            return Err(LoadError::TooNew);
        }
        let (name, samples) = value["name"]
            .as_str()
            .zip(value["samples"].as_str())
            .ok_or(LoadError::Damaged)?;
        let rate = value["rate"]
            .as_u64()
            .and_then(|r| u32::try_from(r).ok())
            .filter(|r| RATES.contains(r))
            .ok_or(LoadError::Damaged)?;
        let channels = match value["channels"].as_u64() {
            Some(1) => 1,
            Some(2) => 2,
            _ => return Err(LoadError::Damaged),
        };
        // Four letters hold three bytes, a sample has two.
        let longest = MAX_SAMPLE_SECONDS as usize * *RATES.end() as usize * 2 * 2;
        if samples.len() > longest.div_ceil(3) * 4 {
            return Err(LoadError::Damaged);
        }
        let bytes = BASE64_STANDARD
            .decode(samples)
            .map_err(|_| LoadError::Damaged)?;
        if bytes.len() % (2 * channels) != 0 {
            return Err(LoadError::Damaged);
        }
        let sample =
            |b: &[u8]| (f32::from(i16::from_le_bytes([b[0], b[1]])) / FULL_SCALE).max(-1.0);
        let frames = bytes
            .chunks_exact(2 * channels)
            .map(|b| [sample(&b[..2]), sample(&b[b.len() - 2..])])
            .collect();
        Ok(Self::new(name, rate, frames))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_keeps_the_sound() {
        let mono = OwnSample::new("Voice", 44_100, vec![[0.5; 2], [-1.0; 2], [0.0; 2]]);
        let stereo = OwnSample::new("Room", 48_000, vec![[0.5, -0.25], [-1.0, 1.0]]);
        assert!(mono.to_text().len() < stereo.to_text().len() + 8);
        for sample in [mono, stereo, OwnSample::new("", 48_000, Vec::new())] {
            let once = OwnSample::from_text(&sample.to_text()).unwrap();
            assert_eq!((once.name(), once.rate), (sample.name(), sample.rate));
            assert_eq!(once.frames.len(), sample.frames.len());
            let sides = once.frames.iter().flatten();
            for (a, b) in sides.zip(sample.frames.iter().flatten()) {
                assert!((a - b).abs() < 2.0e-5);
            }
            assert_eq!(OwnSample::from_text(&once.to_text()).unwrap(), once);
        }
    }

    #[test]
    fn damaged_texts_are_refused() {
        let good = OwnSample::new("a", 48_000, vec![[0.5, 0.1]; 3]).to_text();
        assert!(OwnSample::from_text(&good).is_ok());
        let newer = good.replace("\"format\":1", "\"format\":2");
        assert_eq!(OwnSample::from_text(&newer), Err(LoadError::TooNew));
        for bad in [
            String::new(),
            "{}".into(),
            good[..good.len() / 2].to_owned(),
            good.replace("48000", "0"),
            good.replace("48000", "99999999999"),
            good.replace("\"channels\":2", "\"channels\":0"),
            r#"{"format":1,"name":"a","rate":48000,"channels":2,"samples":"AAAA"}"#.into(),
        ] {
            assert_eq!(OwnSample::from_text(&bad), Err(LoadError::Damaged), "{bad}");
        }
    }

    #[test]
    fn levels_and_lengths_are_limited() {
        let loud = OwnSample::new("a", 1_000, vec![[4.0, f32::NAN]; 40_000]);
        assert_eq!(loud.frames[0], [1.0, 0.0]);
        assert_eq!(loud.seconds(), MAX_SAMPLE_SECONDS);
        assert_eq!(loud.outline(7), [1.0; 7]);
        assert_eq!(OwnSample::new("a", 0, Vec::new()).outline(3), [0.0; 3]);
    }
}
