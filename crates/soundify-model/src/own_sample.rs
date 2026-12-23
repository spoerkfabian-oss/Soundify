//! A recording made or chosen by the user, for the noise source.

use soundify_dsp::Sample;

use crate::own_sounds::{decode, encode, LoadError, OwnSound};

/// Longest recording in samples of one side: 10 seconds at 48 kHz. It is saved in every
/// DAW project that uses it.
pub const MAX_SAMPLE_LEN: usize = 480_000;

/// Longest name in characters.
const MAX_NAME: usize = 60;
/// Number of the format that [`OwnSample::to_text`] writes.
const FORMAT: u64 = 1;

/// A recording with one or two sides, samples from -1 to 1.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnSample {
    name: String,
    sample_rate: u32,
    /// Left and right, equally long; only one if both are the same.
    sides: Vec<Vec<f32>>,
}

impl OwnSample {
    /// Takes over a recording. What is longer than [`MAX_SAMPLE_LEN`] is cut off, broken
    /// samples become silence, and the level is only reduced, and only if it is too high.
    pub fn new(name: &str, sample_rate: u32, left: &[f32], right: &[f32]) -> Self {
        let len = left.len().min(right.len()).min(MAX_SAMPLE_LEN);
        let clean = |s: &f32| if s.is_finite() { *s } else { 0.0 };
        let mut sides: Vec<Vec<f32>> = [left, right]
            .iter()
            .map(|side| side[..len].iter().map(clean).collect())
            .collect();
        if sides[0] == sides[1] {
            sides.truncate(1);
        }
        let peak = sides.iter().flatten().fold(1.0_f32, |p, s| p.max(s.abs()));
        sides.iter_mut().flatten().for_each(|s| *s /= peak);
        Self {
            name: name.chars().take(MAX_NAME).collect(),
            sample_rate: sample_rate.max(1),
            sides,
        }
    }

    /// Display name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Length in seconds.
    pub fn seconds(&self) -> f32 {
        self.sides[0].len() as f32 / self.sample_rate as f32
    }
}

impl OwnSound for OwnSample {
    type Playable = Sample;

    fn build(&self) -> Sample {
        let (left, right) = (&self.sides[0], &self.sides[self.sides.len() - 1]);
        Sample::new(&self.name, self.sample_rate as f32, left, right)
    }

    fn to_text(&self) -> String {
        serde_json::json!({
            "format": FORMAT,
            "name": self.name,
            "sample_rate": self.sample_rate,
            // One side after the other.
            "sides": self.sides.len(),
            "samples": encode(self.sides.iter().flatten()),
        })
        .to_string()
    }

    fn from_text(text: &str) -> Result<Self, LoadError> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|_| LoadError::Damaged)?;
        if value["format"].as_u64().ok_or(LoadError::Damaged)? > FORMAT {
            return Err(LoadError::TooNew);
        }
        let read = || {
            let name = value["name"].as_str()?;
            let rate = u32::try_from(value["sample_rate"].as_u64()?).ok()?;
            let samples = decode(value["samples"].as_str()?)?;
            let sides = value["sides"].as_u64().filter(|s| (1..=2).contains(s))? as usize;
            let len = samples.len() / sides;
            let fits = rate > 0 && len <= MAX_SAMPLE_LEN && len * sides == samples.len();
            let (left, right) = (&samples[..len], &samples[samples.len() - len..]);
            fits.then(|| Self::new(name, rate, left, right))
        };
        read().ok_or(LoadError::Damaged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_and_loading_keeps_the_sample() {
        let (left, right) = ([0.5, -1.0, 0.25], [0.0, 1.0, -0.5]);
        for right in [left, right] {
            let sample = OwnSample::new("Kick \"1\"", 96_000, &left, &right);
            let loaded = OwnSample::from_text(&sample.to_text()).unwrap();
            assert_eq!(loaded.name, sample.name);
            assert_eq!(loaded.sample_rate, 96_000);
            assert_eq!(loaded.sides.len(), sample.sides.len());
            let pairs = loaded
                .sides
                .iter()
                .flatten()
                .zip(sample.sides.iter().flatten());
            pairs.for_each(|(a, b)| assert!((a - b).abs() < 1.0e-4));
            // Again and again: nothing drifts.
            assert_eq!(OwnSample::from_text(&loaded.to_text()), Ok(loaded));
        }
    }

    #[test]
    fn broken_recordings_become_playable() {
        let long = vec![4.0; MAX_SAMPLE_LEN + 5];
        let sample = OwnSample::new("a", 0, &long, &long);
        assert_eq!(sample.sides, [vec![1.0; MAX_SAMPLE_LEN]]);
        let sample = OwnSample::new("a", 1, &[f32::NAN, 0.5], &[f32::INFINITY, 0.5]);
        assert_eq!(sample.sides, [[0.0, 0.5]]);
        OwnSample::new("", 44_100, &[], &[]).build();
    }

    #[test]
    fn damaged_and_newer_texts_are_refused() {
        let good = OwnSample::new("a", 44_100, &[0.5, 0.1], &[0.2, 0.3]).to_text();
        for end in 0..good.len() {
            assert_eq!(OwnSample::from_text(&good[..end]), Err(LoadError::Damaged));
        }
        for (from, to) in [
            ("44100", "0"),
            ("44100", "-3"),
            ("\"sides\":2", "\"sides\":0"),
            ("\"sides\":2", "\"sides\":9"),
        ] {
            assert!(good.contains(from), "{good}");
            let text = good.replace(from, to);
            assert_eq!(OwnSample::from_text(&text), Err(LoadError::Damaged));
        }
        let newer = good.replace("\"format\":1", "\"format\":2");
        assert_eq!(OwnSample::from_text(&newer), Err(LoadError::TooNew));
    }
}
