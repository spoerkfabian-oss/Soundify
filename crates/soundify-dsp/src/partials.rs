//! A recording taken apart into tones that rise, fall and fade, so that its time and its
//! pitch can be changed separately.

use realfft::num_complex::Complex32;
use realfft::RealFftPlanner;
use std::f32::consts::{PI, TAU};

/// Tones at the same time.
pub(crate) const PARTIALS: usize = 128;
/// Time between two pictures of the sound.
const HOP_SECONDS: f32 = 0.0107;
/// Below this, tones are told apart with a long window, above it with a short one that follows
/// quick changes better.
const SPLIT_HERTZ: f32 = 1_500.0;
/// Lengths of the two windows, as near as powers of two allow.
const WINDOW_SECONDS: [f32; 2] = [0.085, 0.0425];
/// Softer tones than this part of the recording's loudest are left out (-90 dB).
const FLOOR: f32 = 3.0e-5;
/// How far a tone may move between two pictures and still be the same one, in octaves.
const NEAR_OCTAVES: f32 = 0.05;

/// The tones at one moment. A tone keeps its place from picture to picture; before another
/// one takes the place, it is empty in at least one of them.
#[derive(Debug, Clone)]
pub(crate) struct Picture {
    /// As octaves above 1 Hz.
    pub pitch: [f32; PARTIALS],
    pub left: [f32; PARTIALS],
    pub right: [f32; PARTIALS],
    /// In cycles, from 0 to 1.
    pub phase: [f32; PARTIALS],
    /// Amplitude of the loudest one.
    pub peak: f32,
}

impl Picture {
    const EMPTY: Self = Self {
        pitch: [0.0; PARTIALS],
        left: [0.0; PARTIALS],
        right: [0.0; PARTIALS],
        phase: [0.0; PARTIALS],
        peak: 0.0,
    };

    pub fn sounds(&self, partial: usize) -> bool {
        self.left[partial] + self.right[partial] > 0.0
    }
}

/// All pictures of a recording.
#[derive(Debug, Clone, Default)]
pub(crate) struct Partials {
    pictures: Vec<Picture>,
    /// Samples of the recording between two pictures.
    hop: usize,
}

/// A tone found in one picture.
#[derive(Debug, Clone, Copy)]
struct Tone {
    pitch: f32,
    sides: [f32; 2],
    phase: f32,
}

impl Tone {
    fn loudness(&self) -> f32 {
        self.sides[0] + self.sides[1]
    }
}

impl Partials {
    /// Takes a recording apart. Allocates and is slow.
    pub fn new(sound: &[[f32; 2]], rate: f32) -> Self {
        let hop = ((HOP_SECONDS * rate) as usize).max(1);
        if sound.is_empty() {
            return Self::default();
        }
        let loudest = sound.iter().flatten().filter(|s| s.is_finite());
        let floor = FLOOR * loudest.fold(0.0_f32, |p, s| p.max(s.abs()));
        let mut finders = [
            Finder::new(rate, WINDOW_SECONDS[0], 15.0..SPLIT_HERTZ),
            Finder::new(rate, WINDOW_SECONDS[1], SPLIT_HERTZ..0.49 * rate),
        ];
        let mut pictures: Vec<Picture> = Vec::with_capacity(sound.len() / hop + 2);
        let mut tones = Vec::new();
        for center in (0..sound.len() + hop).step_by(hop) {
            tones.clear();
            for finder in &mut finders {
                finder.find(sound, center, floor, &mut tones);
            }
            tones.sort_by(|a, b| b.loudness().total_cmp(&a.loudness()));
            tones.truncate(PARTIALS);
            let next = follow(pictures.last(), &tones);
            pictures.push(next);
        }
        Self { pictures, hop }
    }

    /// The pictures before and after a place in samples of the recording, and the part of
    /// the way between them.
    pub fn at(&self, place: f64) -> Option<(&Picture, &Picture, f32)> {
        let at = (place / self.hop.max(1) as f64).max(0.0);
        let before = at as usize;
        let first = self.pictures.get(before).or(self.pictures.last())?;
        let second = self.pictures.get(before.saturating_add(1));
        Some((first, second.unwrap_or(first), at.fract() as f32))
    }

    /// Samples of the recording between two pictures.
    pub fn hop(&self) -> f32 {
        self.hop as f32
    }
}

/// Gives every tone a place: that of the same tone in the picture before, or an empty one.
fn follow(last: Option<&Picture>, tones: &[Tone]) -> Picture {
    let mut next = Picture::EMPTY;
    let mut taken = [false; PARTIALS];
    let mut put = |place: usize, tone: &Tone| {
        next.pitch[place] = tone.pitch;
        [next.left[place], next.right[place]] = tone.sides;
        next.phase[place] = tone.phase;
        next.peak = next.peak.max(tone.loudness());
    };
    let used = |place: usize| last.is_some_and(|l| l.sounds(place));
    let mut others = Vec::new();
    // The loudest first.
    for tone in tones {
        let distance =
            |place: usize| last.map_or(f32::MAX, |l| (l.pitch[place] - tone.pitch).abs());
        let same = (0..PARTIALS)
            .filter(|p| used(*p) && !taken[*p] && distance(*p) < NEAR_OCTAVES)
            .min_by(|a, b| distance(*a).total_cmp(&distance(*b)));
        match same {
            Some(place) => {
                taken[place] = true;
                put(place, tone);
            }
            None => others.push(tone),
        }
    }
    // Those that found no place are the softest.
    let free = (0..PARTIALS).filter(|p| !used(*p));
    for (place, tone) in free.zip(others) {
        put(place, tone);
    }
    next
}

fn window_len(rate: f32, seconds: f32) -> usize {
    let octaves = (seconds * rate).max(64.0).log2().round();
    1 << octaves as usize
}

/// Finds tones of a range with one length of window.
struct Finder {
    transform: std::sync::Arc<dyn realfft::RealToComplex<f32>>,
    window: Vec<f32>,
    input: Vec<f32>,
    bins: [Vec<Complex32>; 2],
    power: Vec<f32>,
    /// Hertz per bin.
    width: f32,
    range: std::ops::Range<f32>,
}

impl Finder {
    fn new(rate: f32, seconds: f32, range: std::ops::Range<f32>) -> Self {
        let len = window_len(rate, seconds);
        let transform = RealFftPlanner::<f32>::new().plan_fft_forward(len);
        let window = |i: usize| 0.5 - 0.5 * (TAU * i as f32 / len as f32).cos();
        Self {
            window: (0..len).map(window).collect(),
            input: transform.make_input_vec(),
            bins: [transform.make_output_vec(), transform.make_output_vec()],
            power: vec![0.0; len / 2 + 1],
            width: rate / len as f32,
            transform,
            range,
        }
    }

    fn find(&mut self, sound: &[[f32; 2]], center: usize, floor: f32, out: &mut Vec<Tone>) {
        let len = self.window.len();
        for (side, bins) in self.bins.iter_mut().enumerate() {
            for (i, (to, w)) in self.input.iter_mut().zip(&self.window).enumerate() {
                let place = (center + i).checked_sub(len / 2);
                let sample = place.and_then(|p| sound.get(p)).map_or(0.0, |s| s[side]);
                *to = if sample.is_finite() { sample * w } else { 0.0 };
            }
            self.transform
                .process(&mut self.input, bins)
                .expect("the buffers were made for this transform");
        }
        let [left, right] = &self.bins;
        for (p, (l, r)) in self.power.iter_mut().zip(left.iter().zip(right)) {
            *p = l.norm_sqr() + r.norm_sqr();
        }
        for k in 1..self.power.len() - 1 {
            let [before, here, after] = [self.power[k - 1], self.power[k], self.power[k + 1]];
            if here <= before || here < after || here <= 0.0 {
                continue;
            }
            // Where the top of a tone lies, from the known shape of the window.
            let (side, other) = if after > before {
                (1.0, after)
            } else {
                (-1.0, before)
            };
            let ratio = (other / here).sqrt();
            let off = side * ((2.0 * ratio - 1.0) / (ratio + 1.0)).clamp(0.0, 0.5);
            let hertz = (k as f32 + off) * self.width;
            if !self.range.contains(&hertz) {
                continue;
            }
            let shape = if off.abs() < 1.0e-3 {
                1.0
            } else {
                (PI * off).sin() / (PI * off * (1.0 - off * off))
            };
            let scale = 4.0 / (len as f32 * shape);
            let sides = [left[k].norm() * scale, right[k].norm() * scale];
            if sides[0].max(sides[1]) <= floor {
                continue;
            }
            // Counted from the middle of the window; as a sine.
            let louder = if sides[0] >= sides[1] {
                left[k]
            } else {
                right[k]
            };
            let turned = if k % 2 == 0 { 0.25 } else { 0.75 };
            out.push(Tone {
                pitch: hertz.log2(),
                sides,
                phase: (louder.arg() / TAU + turned).rem_euclid(1.0),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_tones_are_found_exactly_and_keep_their_places() {
        let rate = 48_000.0;
        let tones = [(110.0, 0.5), (220.0, 0.25), (3_000.0, 0.1)];
        let at = |i: usize| {
            let sine = |(hertz, loud): (f32, f32)| {
                loud * (f64::from(hertz) * i as f64 / 48_000.0 * std::f64::consts::TAU).sin() as f32
            };
            let sum: f32 = tones.map(sine).iter().sum();
            [sum, 0.5 * sum]
        };
        let sound: Vec<[f32; 2]> = (0..48_000).map(at).collect();
        let partials = Partials::new(&sound, rate);
        let (one, two, _) = partials.at(20_000.0).unwrap();
        for (hertz, loud) in tones {
            let near = |p: &usize| (one.pitch[*p].exp2() - hertz).abs() < 0.01 * hertz;
            let place = (0..PARTIALS).filter(|p| one.sounds(*p)).find(near).unwrap();
            for picture in [one, two] {
                let found = picture.pitch[place].exp2();
                assert!((found - hertz).abs() < 0.2, "{found} for {hertz}");
                assert!((picture.left[place] - loud).abs() < 0.02 * loud);
                assert!((picture.right[place] - 0.5 * loud).abs() < 0.02 * loud);
            }
            let start = (20_000.0 / f64::from(partials.hop())).floor() * f64::from(partials.hop());
            let phase = (start / 48_000.0 * f64::from(hertz)).fract() as f32;
            let away = (one.phase[place] - phase + 0.5).rem_euclid(1.0) - 0.5;
            assert!(away.abs() < 0.02, "{hertz}: {away}");
        }
        let loud = (0..PARTIALS).filter(|p| one.left[*p] > 0.003).count();
        assert_eq!(loud, 3);
    }

    #[test]
    fn windows_last_as_long_at_every_rate() {
        for (rate, len) in [(44_100.0, 4_096), (48_000.0, 4_096), (96_000.0, 8_192)] {
            assert_eq!(WINDOW_SECONDS.map(|s| window_len(rate, s)), [len, len / 2]);
        }
    }

    #[test]
    fn odd_recordings_are_harmless() {
        assert!(Partials::new(&[], 48_000.0).at(0.0).is_none());
        for sound in [
            vec![[f32::NAN; 2]; 5],
            vec![[1.0; 2]; 1],
            vec![[0.0; 2]; 9_000],
        ] {
            let partials = Partials::new(&sound, 1_000.0);
            for place in [0.0, -5.0, 1.0e18, f64::NAN, f64::INFINITY] {
                let (a, b, part) = partials.at(place).unwrap();
                assert!((0.0..=1.0).contains(&part) || part.is_nan());
                assert!(a.left.iter().chain(&b.right).all(|x| x.is_finite()));
            }
        }
    }
}
