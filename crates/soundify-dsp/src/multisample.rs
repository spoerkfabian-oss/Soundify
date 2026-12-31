//! Instruments made of many recordings: which key, velocity and turn plays which of them.

use std::f64::consts::PI;
use std::ops::RangeInclusive;

/// Recordings an instrument can have at most, and zones that say when they are played.
pub const MAX_ZONES: usize = 8_192;
/// Samples around a place that are read together.
const TAPS: usize = 16;
/// Places between two samples with weights of their own.
const STEPS: usize = 128;
/// A recording is stored again with half as many samples if it is played more than this many
/// times faster than it was made.
const FASTEST: f32 = 2.6;
/// Shorter loops are repeated until they are at least so long.
const SHORTEST_LOOP: usize = 1_024;
/// Versions with fewer samples.
const MAX_HALVES: usize = 8;
/// Samples to each side that a halving needs.
const REACH: usize = 24;

/// One recording as it is stored: small, because an instrument can have hundreds.
#[derive(Debug, Clone)]
pub struct Recording {
    rate: f32,
    /// Left and right, or only one for both. Silence of [`TAPS`] samples around it.
    sides: Vec<Vec<i16>>,
    /// Versions with a half, a quarter, ... of the samples, for high keys.
    halves: Vec<Vec<Vec<i16>>>,
    /// What the largest number stands for.
    scale: f32,
    /// First and last (not included) sample of the loop.
    looped: Option<[usize; 2]>,
    len: usize,
}

impl Recording {
    /// Prepares a recording with `rate` samples per second. `fastest` is how many times faster
    /// it will be played at most. Allocates and is slow.
    pub fn new(sound: &[[f32; 2]], rate: f32, looped: Option<[usize; 2]>, fastest: f32) -> Self {
        let rate = if rate.is_finite() {
            rate.clamp(1_000.0, 400_000.0)
        } else {
            48_000.0
        };
        let looped = looped.filter(|[start, end]| start < end && *end <= sound.len());
        let mono = sound.iter().all(|[l, r]| l == r);
        let clean = |s: f32| if s.is_finite() { s } else { 0.0 };
        let peak = sound.iter().flatten();
        let peak = peak.fold(1.0e-9_f32, |p, s| p.max(clean(*s).abs()));
        let mut looped_now = looped;
        let sides: Vec<Vec<f32>> = (0..if mono { 1 } else { 2 })
            .map(|side| {
                let mut out: Vec<f32> = sound.iter().map(|s| clean(s[side]) / peak).collect();
                if let Some([start, end]) = looped {
                    // What comes behind the loop is never heard. The loop goes on instead, so
                    // that nothing is heard where it starts over.
                    out.truncate(end);
                    let cycle = out[start..].to_vec();
                    let times = SHORTEST_LOOP.div_ceil(cycle.len());
                    for _ in 1..times {
                        out.extend_from_slice(&cycle);
                    }
                    looped_now = Some([start, out.len()]);
                }
                out
            })
            .collect();
        let len = sides.first().map_or(0, Vec::len);
        let mut halves = Vec::new();
        let mut speed = fastest / FASTEST;
        // Behind a loop its beginning follows, or it would click where it starts over. Every
        // halving needs some of that.
        let levels = speed.max(1.0).log2().ceil().min(MAX_HALVES as f32) as u32;
        let behind = (REACH + 2 * TAPS) << levels;
        let mut last = sides.clone();
        if let (Some([start, end]), true) = (looped_now, speed > 1.0) {
            for side in &mut last {
                let cycle = side[start..end].to_vec();
                side.extend(cycle.iter().cycle().take(behind));
            }
        }
        while speed > 1.0 && last[0].len() > 2 * TAPS && halves.len() < MAX_HALVES {
            last = last.iter().map(|side| halve(side)).collect();
            halves.push(last.iter().map(|side| pack(side, None)).collect());
            speed /= 2.0;
        }
        Self {
            rate,
            sides: sides.iter().map(|side| pack(side, looped_now)).collect(),
            halves,
            scale: peak / f32::from(i16::MAX),
            looped: looped_now,
            len,
        }
    }

    /// Memory it takes, in bytes.
    pub fn size(&self) -> usize {
        let all = self.halves.iter().flatten().chain(&self.sides);
        2 * all.map(Vec::len).sum::<usize>()
    }
}

/// With room to read around both ends, as numbers of 16 bits.
fn pack(sound: &[f32], looped: Option<[usize; 2]>) -> Vec<i16> {
    let number = |s: f32| (s * f32::from(i16::MAX)).round() as i16;
    let mut out = Vec::with_capacity(sound.len() + 2 * TAPS);
    out.resize(TAPS, 0);
    out.extend(sound.iter().map(|s| number(*s)));
    match looped {
        Some([start, end]) => {
            let cycle = sound[start..end].iter().cycle();
            out.extend(cycle.take(TAPS).map(|s| number(*s)));
        }
        None => out.resize(sound.len() + 2 * TAPS, 0),
    }
    out
}

/// Every second sample, after the upper half of the frequencies was removed.
fn halve(sound: &[f32]) -> Vec<f32> {
    const SIDE: isize = REACH as isize;
    let weights: Vec<f32> = (-SIDE..=SIDE)
        .map(|i| (0.45 * sinc(0.45 * i as f64) * window(i as f64 / (SIDE + 1) as f64)) as f32)
        .collect();
    (0..sound.len().div_ceil(2))
        .map(|i| {
            let around = (-SIDE..=SIDE).zip(&weights);
            let sum = around.filter_map(|(k, w)| {
                let place = usize::try_from(2 * i as isize + k).ok()?;
                Some(sound.get(place)? * w)
            });
            sum.sum::<f32>().clamp(-1.0, 1.0)
        })
        .collect()
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1.0e-9 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// From -1 to 1 (Blackman).
fn window(x: f64) -> f64 {
    0.42 + 0.5 * (PI * x).cos() + 0.08 * (2.0 * PI * x).cos()
}

/// When a recording is played, and how.
#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    /// Place in the list of recordings.
    pub recording: usize,
    /// Keys that play it.
    pub keys: RangeInclusive<u8>,
    /// Velocities that play it, 0 to 127.
    pub velocities: RangeInclusive<u8>,
    /// It gets louder from the first velocity to the second.
    pub fade_in: Option<[f32; 2]>,
    /// It gets softer from the first velocity to the second.
    pub fade_out: Option<[f32; 2]>,
    /// It plays one of so many turns, and which, counted from 0.
    pub turns: [u32; 2],
    /// It plays if a random number from 0 to 1 lies in here.
    pub random: [f32; 2],
    /// Key at which it sounds as recorded.
    pub root: f32,
    /// Transposition in semitones.
    pub tune: f32,
    /// How far the pitch follows the keys; 1 is normal, 0 not at all.
    pub tracking: f32,
    /// Levels of the left and the right side.
    pub gains: [f32; 2],
    /// Sample where it starts.
    pub start: usize,
    /// Sample where it ends.
    pub end: usize,
}

impl Default for Zone {
    fn default() -> Self {
        Self {
            recording: 0,
            keys: 0..=127,
            velocities: 0..=127,
            fade_in: None,
            fade_out: None,
            turns: [1, 0],
            random: [0.0, 1.0],
            root: 60.0,
            tune: 0.0,
            tracking: 1.0,
            gains: [1.0; 2],
            start: 0,
            end: usize::MAX,
        }
    }
}

impl Zone {
    /// How many times faster its recording is played at most. `rates` are the samples per
    /// second of the recording and of the output.
    pub fn fastest(&self, rate: f32) -> f32 {
        // One key more for bends and tuning.
        let up = (f32::from(*self.keys.end()) + 1.0 - self.root) * self.tracking + self.tune;
        (up / 12.0).exp2() * rate / 44_100.0
    }

    /// Its level for a velocity from 0 to 127.
    fn level(&self, velocity: f32) -> f32 {
        let part = |[from, to]: [f32; 2]| {
            if to > from {
                ((velocity - from) / (to - from)).clamp(0.0, 1.0)
            } else if velocity >= to {
                1.0
            } else {
                0.0
            }
        };
        let up = self.fade_in.map_or(1.0, part);
        let down = self.fade_out.map_or(0.0, part);
        // Equal power, so that the middle is not softer.
        (up * (1.0 - down)).sqrt()
    }
}

/// A note as the zones see it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Press {
    pub key: u8,
    /// 0 to 1.
    pub velocity: f32,
    /// Notes before this one.
    pub turn: u32,
    /// 0 to 1.
    pub random: f32,
}

/// An instrument, ready to play.
#[derive(Debug, Clone)]
pub struct Multisample {
    recordings: Vec<Recording>,
    zones: Vec<Zone>,
    /// The zones of every key.
    by_key: Vec<Vec<u16>>,
    /// Weights for reading between samples: for every step, those of all taps.
    weights: Vec<[f32; TAPS]>,
}

impl Multisample {
    /// Puts recordings and zones together. Zones without a recording are left out. Allocates.
    pub fn new(recordings: Vec<Recording>, mut zones: Vec<Zone>) -> Self {
        zones.retain(|z| recordings.get(z.recording).is_some_and(|r| r.len > 0));
        zones.truncate(MAX_ZONES);
        for zone in &mut zones {
            let len = recordings[zone.recording].len;
            zone.end = zone.end.min(len);
            zone.start = zone.start.min(zone.end);
            let finite = |x: f32, other: f32| if x.is_finite() { x } else { other };
            zone.root = finite(zone.root, 60.0).clamp(-200.0, 300.0);
            zone.tune = finite(zone.tune, 0.0).clamp(-200.0, 200.0);
            zone.tracking = finite(zone.tracking, 1.0).clamp(-12.0, 12.0);
            zone.gains = zone.gains.map(|g| finite(g, 0.0).clamp(-64.0, 64.0));
        }
        let of_key = |key: u8| {
            let all = zones.iter().enumerate();
            let mine = all.filter(|(_, z)| z.keys.contains(&key));
            mine.map(|(i, _)| i as u16).collect()
        };
        let by_key = (0..128).map(of_key).collect();
        let weights = (0..=STEPS)
            .map(|step| {
                let t = step as f64 / STEPS as f64;
                let half = TAPS as f64 / 2.0;
                let mut row: [f64; TAPS] = std::array::from_fn(|i| {
                    let x = i as f64 - (half - 1.0) - t;
                    sinc(x) * window(x / half)
                });
                let sum: f64 = row.iter().sum();
                row.iter_mut().for_each(|w| *w /= sum);
                row.map(|w| w as f32)
            })
            .collect();
        Self {
            recordings,
            zones,
            by_key,
            weights,
        }
    }

    /// Memory that the recordings take, in bytes.
    pub fn size(&self) -> usize {
        self.recordings.iter().map(Recording::size).sum()
    }

    /// Keys that play something.
    pub fn keys(&self) -> Option<RangeInclusive<u8>> {
        let used = |k: &u8| !self.by_key[usize::from(*k)].is_empty();
        Some((0..128).find(used)?..=(0..128).rev().find(used)?)
    }

    /// Number of zones.
    pub fn zone_count(&self) -> usize {
        self.zones.len()
    }

    /// The zones that a note plays and their levels.
    pub(crate) fn choose(&self, press: Press) -> impl Iterator<Item = (u16, f32)> + '_ {
        let velocity = (press.velocity * 127.0).clamp(1.0, 127.0);
        let key = self.by_key.get(usize::from(press.key));
        key.into_iter().flatten().filter_map(move |i| {
            let zone = self.zones.get(usize::from(*i))?;
            let turns = zone.turns[0].max(1);
            let plays = zone.velocities.contains(&(velocity.round() as u8))
                && press.turn % turns == zone.turns[1] % turns
                && press.random >= zone.random[0]
                && (press.random < zone.random[1] || zone.random[1] >= 1.0);
            let level = zone.level(velocity);
            (plays && level > 0.0).then_some((*i, level))
        })
    }

    pub(crate) fn zone(&self, i: u16) -> Option<(&Zone, &Recording)> {
        let zone = self.zones.get(usize::from(i))?;
        Some((zone, self.recordings.get(zone.recording)?))
    }

    /// The version of a recording for playing it `speed` times faster.
    pub(crate) fn view<'a>(&'a self, recording: &'a Recording, speed: f32) -> View<'a> {
        let mut sides = &recording.sides;
        let mut part = 1.0;
        let mut left = speed.abs();
        for half in &recording.halves {
            if left <= FASTEST {
                break;
            }
            (sides, part, left) = (half, 0.5 * part, 0.5 * left);
        }
        let first = sides.first().map_or(&[][..], Vec::as_slice);
        View {
            left: first,
            right: sides.get(1).map(Vec::as_slice),
            weights: &self.weights,
            part,
            // Even the last version cannot save tones that are still too high. They fade out.
            scale: recording.scale * (3.0 - 2.0 * left / FASTEST).clamp(0.0, 1.0),
        }
    }
}

impl Recording {
    /// Samples per second.
    pub(crate) fn rate(&self) -> f32 {
        self.rate
    }

    pub(crate) fn looped(&self) -> Option<[f64; 2]> {
        self.looped.map(|l| l.map(|place| place as f64))
    }
}

/// One version of a recording, read at places counted in its original samples.
#[derive(Debug, Clone, Copy)]
pub(crate) struct View<'a> {
    left: &'a [i16],
    right: Option<&'a [i16]>,
    weights: &'a [[f32; TAPS]],
    part: f64,
    scale: f32,
}

impl View<'_> {
    /// The sound at a place, silence outside.
    #[inline]
    pub fn read(&self, place: f64) -> [f32; 2] {
        // The first of the taps lies 7 samples before the place.
        let at = place * self.part + (TAPS - (TAPS / 2 - 1)) as f64;
        // Also false for what is not a number.
        if !(0.0..2.0e9).contains(&at) {
            return [0.0; 2];
        }
        let i = at as i32;
        let Ok(first) = usize::try_from(i) else {
            return [0.0; 2];
        };
        let steps = (at - f64::from(i)) as f32 * STEPS as f32;
        let step = steps as usize;
        let t = steps - step as f32;
        let Some([a, b]) = self.weights.get(step..).and_then(|w| w.first_chunk::<2>()) else {
            return [0.0; 2];
        };
        let weights: [f32; TAPS] = std::array::from_fn(|n| a[n] + (b[n] - a[n]) * t);
        let sum = |side: &[i16]| {
            let near = side.get(first..).and_then(|s| s.first_chunk::<TAPS>());
            let Some(near) = near else { return 0.0 };
            // Four sums, which the processor adds up at once.
            let mut sums = [0.0_f32; 4];
            for (near, weights) in near.chunks_exact(4).zip(weights.chunks_exact(4)) {
                for ((sum, x), weight) in sums.iter_mut().zip(near).zip(weights) {
                    *sum += f32::from(*x) * weight;
                }
            }
            sums.iter().sum::<f32>() * self.scale
        };
        let left = sum(self.left);
        [left, self.right.map_or(left, sum)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(cycles: f64, len: usize) -> Vec<[f32; 2]> {
        let at = |i: usize| (i as f64 * cycles * 2.0 * PI).sin() as f32;
        (0..len).map(|i| [0.5 * at(i); 2]).collect()
    }

    fn one(sound: &[[f32; 2]], looped: Option<[usize; 2]>, fastest: f32) -> Multisample {
        let recording = Recording::new(sound, 48_000.0, looped, fastest);
        Multisample::new(vec![recording], vec![Zone::default()])
    }

    #[test]
    fn it_reads_what_was_recorded_also_between_samples() {
        for cycles in [0.01, 0.1, 0.3] {
            let m = one(&sine(cycles, 4_000), None, 1.0);
            let view = m.view(&m.recordings[0], 1.0);
            for i in 0..3_000 {
                let place = 100.0 + f64::from(i) * 1.013;
                let wanted = 0.5 * (place * cycles * 2.0 * PI).sin() as f32;
                let [l, r] = view.read(place);
                assert!((l - wanted).abs() < 1.0e-3 && l == r, "{cycles} {place}");
            }
            for outside in [-1.0e12, -20.0, 1.0e6, f64::INFINITY, f64::NAN] {
                assert!(view.read(outside)[0].abs() < 0.3, "{outside}");
            }
        }
    }

    #[test]
    fn loops_go_on_without_a_seam() {
        // Ten samples are one cycle: too short for a loop of its own.
        let m = one(&sine(0.1, 200), Some([100, 110]), 1.0);
        let [start, end] = m.recordings[0].looped().unwrap();
        assert!(end - start >= 1_024.0 && (end - start) % 10.0 == 0.0);
        let view = m.view(&m.recordings[0], 1.0);
        for k in 0..20 {
            let away = f64::from(k) * 0.37;
            let [a, _] = view.read(end - 4.0 + away);
            let wanted = 0.5 * ((end - 4.0 + away) * 0.1 * 2.0 * PI).sin() as f32;
            assert!((a - wanted).abs() < 1.0e-3, "{k}");
        }
    }

    #[test]
    fn fast_ones_leave_out_what_would_be_too_high() {
        let m = one(&sine(0.4, 20_000), None, 12.0);
        let peak = |speed: f32| {
            let view = m.view(&m.recordings[0], speed);
            (0..2_000).fold(0.0_f32, |p, i| p.max(view.read(500.0 + f64::from(i))[0]))
        };
        assert!(peak(1.0) > 0.45 && peak(2.5) > 0.45);
        assert!(peak(5.0) < 0.01 && peak(100.0) == 0.0);
    }

    #[test]
    fn keys_velocities_turns_and_chance_choose_the_zone() {
        let recording = Recording::new(&sine(0.1, 100), 48_000.0, None, 1.0);
        let zone = |keys, velocities, turns, random| Zone {
            keys,
            velocities,
            turns,
            random,
            ..Zone::default()
        };
        let m = Multisample::new(
            vec![recording],
            vec![
                zone(0..=59, 0..=127, [1, 0], [0.0, 1.0]),
                zone(60..=60, 0..=63, [2, 0], [0.0, 1.0]),
                zone(60..=60, 0..=63, [2, 1], [0.0, 1.0]),
                zone(60..=60, 64..=127, [1, 0], [0.0, 0.5]),
                zone(60..=60, 64..=127, [1, 0], [0.5, 1.0]),
                Zone {
                    recording: 7,
                    ..Zone::default()
                },
            ],
        );
        let chosen = |key, velocity, turn, random| -> Vec<u16> {
            let press = Press {
                key,
                velocity,
                turn,
                random,
            };
            m.choose(press).map(|(zone, _)| zone).collect()
        };
        assert_eq!(chosen(20, 1.0, 5, 0.1), [0]);
        assert_eq!(chosen(60, 0.2, 4, 0.1), [1]);
        assert_eq!(chosen(60, 0.2, 5, 0.1), [2]);
        assert_eq!(chosen(60, 1.0, 5, 0.1), [3]);
        assert_eq!(chosen(60, 1.0, 5, 1.0), [4]);
        assert!(chosen(61, 1.0, 5, 0.9).is_empty() && chosen(255, 1.0, 5, 0.9).is_empty());
        assert_eq!(m.keys(), Some(0..=60));
    }

    #[test]
    fn velocities_blend_between_zones() {
        let fade = Zone {
            fade_in: Some([40.0, 60.0]),
            fade_out: Some([100.0, 120.0]),
            ..Zone::default()
        };
        for (velocity, level) in [
            (30.0, 0.0),
            (50.0, 0.5),
            (80.0, 1.0),
            (110.0, 0.5),
            (127.0, 0.0),
        ] {
            assert!((fade.level(velocity).powi(2) - level).abs() < 1.0e-6);
        }
    }

    #[test]
    fn odd_recordings_are_harmless() {
        for sound in [
            vec![],
            vec![[f32::NAN, f32::INFINITY]; 3],
            vec![[1.0; 2]; 1],
        ] {
            for looped in [None, Some([0, 1]), Some([2, 1]), Some([0, usize::MAX])] {
                let recording = Recording::new(&sound, f32::NAN, looped, f32::INFINITY);
                let zone = Zone {
                    root: f32::NAN,
                    gains: [f32::INFINITY; 2],
                    ..Zone::default()
                };
                let m = Multisample::new(vec![recording], vec![zone]);
                if let Some((zone, recording)) = m.zone(0) {
                    assert!(zone.gains[0].is_finite() && zone.root.is_finite());
                    assert!(m.view(recording, 1.0).read(0.5)[0].is_finite());
                }
            }
        }
    }
}
