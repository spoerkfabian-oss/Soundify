//! Plays instruments made of many recordings. Those that are played much faster than they were
//! made run at the double sample rate like the sampler, so that nothing folds back.

use crate::halfband::DOUBLE_BLOCK;
use crate::multisample::{Multisample, Press, View, Zone};
use crate::oscillator::StereoBlock;
use crate::sampler::{SampleBlock, Voices};

/// Recordings that one oscillator plays at the same time for a note. Several zones share them
/// with the unison voices.
const MAX_HEADS: usize = 8;
/// Zones that sound together for one note.
const MAX_LAYERS: usize = 4;
/// Fade where a recording is cut.
const CUT_SECONDS: f32 = 0.002;
/// Above this speed a recording runs at the double rate: what folds back below it lies above
/// 20 kHz.
const FAST: f32 = 1.16;
/// Below this one it returns to the normal rate.
const SLOW: f32 = 1.0;
/// Unison voices begin up to this far apart, or they would add up to a loud burst.
const SPREAD_SECONDS: f32 = 0.01;

#[derive(Debug, Clone, Copy, Default)]
struct Head {
    zone: u16,
    voice: u8,
    sounds: bool,
    /// The loop has started over. It may begin before the start of the zone.
    looping: bool,
    /// Whether it runs at the double rate; none before the first block.
    double: Option<bool>,
    level: f32,
    /// In samples of the recording; before the start of the zone it waits.
    place: f64,
}

/// The state of an instrument in one oscillator of one note.
#[derive(Debug, Clone, Copy, Default)]
pub struct ZonePlayer {
    fresh: bool,
    turn: u32,
    random: u32,
    /// The key that chose the zones.
    key: u8,
    heads: [Head; MAX_HEADS],
    /// Semitones that a glide is away from the played key. Recordings are chosen for the key.
    pub glide: f32,
}

impl ZonePlayer {
    /// Gets ready for a note. `turn` counts the notes.
    pub fn start(&mut self, seed: u32, turn: u32) {
        *self = Self {
            fresh: true,
            turn,
            // A key that is pressed again has the same seed.
            random: (seed ^ turn.wrapping_mul(0x9E37_79B9)) | 1,
            glide: self.glide,
            ..Self::default()
        };
    }

    /// From 0 to 1.
    fn random(&mut self) -> f32 {
        // xorshift32
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        (self.random >> 8) as f32 / 16_777_216.0
    }

    fn choose(
        &mut self,
        m: &Multisample,
        block: &SampleBlock,
        count: usize,
        key: f32,
        velocity: f32,
    ) {
        self.key = key.round().clamp(0.0, 127.0) as u8;
        let press = Press {
            key: self.key,
            velocity,
            turn: self.turn,
            random: self.random(),
        };
        let mut layers = [(0, 0.0); MAX_LAYERS];
        let mut used = 0;
        for (layer, chosen) in layers.iter_mut().zip(m.choose(press)) {
            *layer = chosen;
            used += 1;
        }
        let count = count.clamp(1, 16);
        let voices = count.min(MAX_HEADS / used.max(1));
        // Fewer voices than wanted are as loud together.
        let share = (count as f32 / voices as f32).sqrt();
        for v in 0..voices {
            // Spread over all, so that the outermost ones are among them.
            let voice = if voices < 2 {
                count / 2
            } else {
                v * (count - 1) / (voices - 1)
            };
            let late = if voices == 1 {
                0.0
            } else {
                self.random() * SPREAD_SECONDS
            };
            for (l, (zone, level)) in layers.iter().take(used).enumerate() {
                let Some((z, recording)) = m.zone(*zone) else {
                    continue;
                };
                let skipped = f64::from(block.settings().start.clamp(0.0, 1.0));
                let start = z.start as f64 + skipped * (z.end - z.start) as f64;
                self.heads[v * used + l] = Head {
                    zone: *zone,
                    voice: voice as u8,
                    sounds: true,
                    looping: false,
                    double: None,
                    level: level * share,
                    place: start - f64::from(late * recording.rate()),
                };
            }
        }
    }

    /// Adds `len` samples to `out`, and what would fold back at the normal rate to `double`,
    /// two samples for each. `note` is the pitch in cycles per sample.
    #[allow(clippy::too_many_arguments)]
    pub fn play(
        &mut self,
        m: &Multisample,
        block: &SampleBlock,
        voices: &Voices,
        [note, velocity]: [f32; 2],
        sample_rate: f32,
        len: usize,
        out: &mut StereoBlock,
        double: &mut [[f32; DOUBLE_BLOCK]; 2],
    ) {
        // Transposed, for example by OCT, it plays the recordings of that key.
        let key =
            |ratio: f32| 69.0 + 12.0 * (note * ratio * sample_rate / 440.0).max(1.0e-9).log2();
        if std::mem::take(&mut self.fresh) {
            self.choose(
                m,
                block,
                voices.count,
                key(voices.middle()) - self.glide,
                velocity,
            );
        }
        let base = f32::from(self.key);
        for head in self.heads.iter_mut().filter(|h| h.sounds) {
            let Some((zone, recording)) = m.zone(head.zone) else {
                head.sounds = false;
                continue;
            };
            let voice = usize::from(head.voice) % voices.ratios.len();
            let bent = key(voices.ratios[voice]) - base;
            let semitones = (base - zone.root) * zone.tracking + zone.tune + bent;
            let speed = (semitones / 12.0).exp2() * recording.rate() / sample_rate.max(1.0);
            let speed = speed.clamp(0.0, 1.0e5);
            let part = Part {
                view: m.view(recording, speed),
                zone,
                looped: recording.looped(),
                cut: f64::from(CUT_SECONDS * recording.rate()),
                speed: f64::from(speed),
            };
            let level = |gains: [f32; 2]| [0, 1].map(|s| gains[s] * zone.gains[s] * head.level);
            let (from, to) = (level(voices.from[voice]), level(voices.to[voice]));
            let was = head.double;
            head.double = match was {
                Some(true) => Some(speed > SLOW),
                _ => Some(speed > FAST),
            };
            let mut add = |head: &mut Head, twice: bool, from, to| {
                if twice {
                    part.add(head, 2, from, to, 2 * len, double);
                } else {
                    part.add(head, 1, from, to, len, out);
                }
            };
            match (was, head.double) {
                (Some(old), Some(new)) if old != new => {
                    // From one to the other within this block.
                    add(&mut head.clone(), old, from, [0.0; 2]);
                    add(head, new, [0.0; 2], to);
                }
                (_, twice) => add(head, twice == Some(true), from, to),
            }
        }
    }
}

/// What a head plays in this block.
struct Part<'a> {
    view: View<'a>,
    zone: &'a Zone,
    looped: Option<[f64; 2]>,
    /// Length of the fade at the end.
    cut: f64,
    /// Samples of the recording for each of the output.
    speed: f64,
}

impl Part<'_> {
    /// Adds `len` samples, `rate` of them for each of the output.
    fn add<const N: usize>(
        &self,
        head: &mut Head,
        rate: u8,
        from: [f32; 2],
        to: [f32; 2],
        len: usize,
        out: &mut [[f32; N]; 2],
    ) {
        let step = self.speed / f64::from(rate);
        let (start, end) = (self.zone.start as f64, self.zone.end as f64);
        let mut gain = from;
        let steps = [0, 1].map(|s| (to[s] - from[s]) / len.max(1) as f32);
        let [left, right] = out;
        for (l, r) in left.iter_mut().zip(right).take(len) {
            if head.place >= start || head.looping {
                let [a, b] = self.view.read(head.place);
                let fade = match self.looped {
                    Some(_) => 1.0,
                    None => ((end - head.place) / self.cut).clamp(0.0, 1.0) as f32,
                };
                *l += a * gain[0] * fade;
                *r += b * gain[1] * fade;
            }
            gain[0] += steps[0];
            gain[1] += steps[1];
            head.place += step;
            match self.looped {
                Some([from, to]) if head.place >= to => {
                    head.looping = true;
                    head.place = from + (head.place - to).rem_euclid((to - from).max(1.0));
                }
                None if head.place >= end => {
                    head.sounds = false;
                    break;
                }
                _ => {}
            }
        }
    }
}
